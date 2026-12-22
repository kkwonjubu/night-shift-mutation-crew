use std::borrow::Cow;
use std::ffi::OsStr;
use std::io::{self, Write};
use std::mem;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{Result, anyhow};
use crossbeam_channel::{Receiver, RecvTimeoutError, SendError, Sender, bounded};
use etcetera::BaseStrategy;
use ignore::overrides::{Override, OverrideBuilder};
use ignore::{WalkBuilder, WalkParallel, WalkState};

use crate::config::Config;
use crate::dir_entry::DirEntry;
use crate::exec;
use crate::exit_codes::{ExitCode, merge_exitcodes};
use crate::output;
use crate::patterns::Patterns;

/// The receiver thread can either be buffering results or directly streaming to the console.
#[derive(PartialEq)]
enum ReceiverMode {
    /// Receiver is still buffering in order to sort the results, if the search finishes fast
    /// enough.
    Buffering,

    /// Receiver is directly printing results to the output.
    Streaming,
}

/// The Worker threads can result in a valid entry having PathBuf or an error.
#[allow(clippy::large_enum_variant)]
#[derive(Debug)]
pub enum WorkerResult {
    // Errors should be rare, so it's probably better to allow large_enum_variant than
    // to box the Entry variant
    Entry(DirEntry),
    Error(ignore::Error),
}

/// A batch of WorkerResults to send over a channel.
#[derive(Clone)]
struct Batch {
    items: Arc<Mutex<Option<Vec<WorkerResult>>>>,
}

impl Batch {
    fn new() -> Self {
        Self {
            items: Arc::new(Mutex::new(Some(vec![]))),
        }
    }

    fn lock(&self) -> MutexGuard<'_, Option<Vec<WorkerResult>>> {
        self.items.lock().unwrap()
    }
}

impl IntoIterator for Batch {
    type Item = WorkerResult;
    type IntoIter = std::vec::IntoIter<WorkerResult>;

    fn into_iter(self) -> Self::IntoIter {
        self.lock().take().unwrap().into_iter()
    }
}

/// Wrapper that sends batches of items at once over a channel.
struct BatchSender {
    batch: Batch,
    tx: Sender<Batch>,
    limit: usize,
}

impl BatchSender {
    fn new(tx: Sender<Batch>, limit: usize) -> Self {
        Self {
            batch: Batch::new(),
            tx,
            limit,
        }
    }

    /// Check if we need to flush a batch.
    fn needs_flush(&self, batch: Option<&Vec<WorkerResult>>) -> bool {
        match batch {
            // Limit the batch size to provide some backpressure
            Some(vec) => vec.len() >= self.limit,
            // Batch was already taken by the receiver, so make a new one
            None => true,
        }
    }

    /// Add an item to a batch.
    fn send(&mut self, item: WorkerResult) -> Result<(), SendError<()>> {
        let mut batch = self.batch.lock();

        if self.needs_flush(batch.as_ref()) {
            drop(batch);
            self.batch = Batch::new();
            batch = self.batch.lock();
        }

        let items = batch.as_mut().unwrap();
        items.push(item);

        if items.len() == 1 {
            // New batch, send it over the channel
            self.tx
                .send(self.batch.clone())
                .map_err(|_| SendError(()))?;
        }

        Ok(())
    }
}

/// Maximum size of the output buffer before flushing results to the console
const MAX_BUFFER_LENGTH: usize = 1000;
/// Default duration until output buffering switches to streaming.
const DEFAULT_MAX_BUFFER_TIME: Duration = Duration::from_millis(100);

/// Wrapper for the receiver thread's buffering behavior.
struct ReceiverBuffer<'a, W> {
    /// The configuration.
    config: &'a Config,
    /// For shutting down the senders.
    quit_flag: &'a AtomicBool,
    /// The ^C notifier.
    interrupt_flag: &'a AtomicBool,
    /// Receiver for worker results.
    rx: Receiver<Batch>,
    /// Standard output.
    stdout: W,
    /// The current buffer mode.
    mode: ReceiverMode,
    /// The deadline to switch to streaming mode.
    deadline: Instant,
    /// The buffer of quickly received paths.
    buffer: Vec<DirEntry>,
    /// Result count.
    num_results: usize,
}

impl<'a, W: Write> ReceiverBuffer<'a, W> {
    /// Create a new receiver buffer.
    fn new(state: &'a WorkerState, rx: Receiver<Batch>, stdout: W) -> Self {
        let config = &state.config;
        let quit_flag = state.quit_flag.as_ref();
        let interrupt_flag = state.interrupt_flag.as_ref();
        let max_buffer_time = config.max_buffer_time.unwrap_or(DEFAULT_MAX_BUFFER_TIME);
        let deadline = Instant::now() + max_buffer_time;

        Self {
            config,
            quit_flag,
            interrupt_flag,
            rx,
            stdout,
            mode: ReceiverMode::Buffering,
            deadline,
            buffer: Vec::with_capacity(MAX_BUFFER_LENGTH),
            num_results: 0,
        }
    }

    /// Process results until finished.
    fn process(&mut self) -> ExitCode {
        loop {
            if let Err(ec) = self.poll() {
                self.quit_flag.store(true, Ordering::Relaxed);
                return ec;
            }
        }
    }

    /// Receive the next worker result.
    fn recv(&self) -> Result<Batch, RecvTimeoutError> {
        match self.mode {
            ReceiverMode::Buffering => {
                // Wait at most until we should switch to streaming
                self.rx.recv_deadline(self.deadline)
            }
            ReceiverMode::Streaming => {
                // Wait however long it takes for a result
                Ok(self.rx.recv()?)
            }
        }
    }

    /// Wait for a result or state change.
    fn poll(&mut self) -> Result<(), ExitCode> {
        match self.recv() {
            Ok(batch) => {
                for result in batch {
                    match result {
                        WorkerResult::Entry(dir_entry) => {
                            if self.config.quiet {
                                return Err(ExitCode::HasResults(true));
                            }

                            match self.mode {
                                ReceiverMode::Buffering => {
                                    self.buffer.push(dir_entry);
                                    if self.buffer.len() > MAX_BUFFER_LENGTH {
                                        self.stream()?;
                                    }
                                }
                                ReceiverMode::Streaming => {
                                    self.print(&dir_entry)?;
                                }
                            }

                            self.num_results += 1;
                            if let Some(max_results) = self.config.max_results
                                && self.num_results >= max_results
                            {
                                return self.stop();
                            }
                        }
                        WorkerResult::Error(err) => {
                            if self.config.show_filesystem_errors {
                                print_error!("{}", err);
                            }
                        }
                    }
                }

                // If we don't have another batch ready, flush before waiting
                if self.mode == ReceiverMode::Streaming && self.rx.is_empty() {
                    self.flush()?;
                }
            }
            Err(RecvTimeoutError::Timeout) => {
                self.stream()?;
            }
            Err(RecvTimeoutError::Disconnected) => {
                return self.stop();
            }
        }

        Ok(())
    }

    /// Output a path.
    fn print(&mut self, entry: &DirEntry) -> Result<(), ExitCode> {
        if let Err(e) = output::print_entry(&mut self.stdout, entry, self.config)
            && e.kind() != ::std::io::ErrorKind::BrokenPipe
        {
            print_error!("Could not write to output: {}", e);
            return Err(ExitCode::GeneralError);
        }

        if self.interrupt_flag.load(Ordering::Relaxed) {
            // Ignore any errors on flush, because we're about to exit anyway
            let _ = self.flush();
            return Err(ExitCode::KilledBySigint);
        }

        Ok(())
    }

    /// Switch ourselves into streaming mode.
    fn stream(&mut self) -> Result<(), ExitCode> {
        self.mode = ReceiverMode::Streaming;

        let buffer = mem::take(&mut self.buffer);
        for path in buffer {
            self.print(&path)?;
        }

        self.flush()
    }

    /// Stop looping.
    fn stop(&mut self) -> Result<(), ExitCode> {
        if self.mode == ReceiverMode::Buffering {
            self.buffer.sort();
            self.stream()?;
        }

        if self.config.quiet {
            Err(ExitCode::HasResults(self.num_results > 0))
        } else {
            Err(ExitCode::Success)
        }
    }

    /// Flush stdout if necessary.
    fn flush(&mut self) -> Result<(), ExitCode> {
        if self.stdout.flush().is_err() {
            // Probably a broken pipe. Exit gracefully.
            return Err(ExitCode::GeneralError);
        }
        Ok(())
    }
}

/// State shared by the sender and receiver threads.
struct WorkerState {
    /// The search patterns.
    patterns: Patterns,
    /// The command line configuration.
    config: Config,
    /// Flag for cleanly shutting down the parallel walk
    quit_flag: Arc<AtomicBool>,
    /// Flag specifically for quitting due to ^C
    interrupt_flag: Arc<AtomicBool>,
}

impl WorkerState {
    fn new(patterns: Patterns, config: Config) -> Self {
        let quit_flag = Arc::new(AtomicBool::new(false));
        let interrupt_flag = Arc::new(AtomicBool::new(false));

        Self {
            patterns,
            config,
            quit_flag,
            interrupt_flag,
        }
    }

    fn build_overrides(&self, paths: &[PathBuf]) -> Result<Override> {
        let first_path = &paths[0];
        let config = &self.config;

        let mut builder = OverrideBuilder::new(first_path);

        for pattern in &config.exclude_patterns {
            builder
                .add(pattern)
                .map_err(|e| anyhow!("Malformed exclude pattern: {}", e))?;
        }

        builder
            .build()
            .map_err(|_| anyhow!("Mismatch in exclude patterns"))
    }

    fn build_walker(&self, paths: &[PathBuf]) -> Result<WalkParallel> {
        let first_path = &paths[0];
        let config = &self.config;
        let overrides = self.build_overrides(paths)?;

        let mut builder = WalkBuilder::new(first_path);
        builder
            .hidden(config.ignore_hidden)
            .ignore(config.read_fdignore)
            .parents(config.read_parent_ignore && (config.read_fdignore || config.read_vcsignore))
            .git_ignore(config.read_vcsignore)
            .git_global(config.read_vcsignore)
            .git_exclude(config.read_vcsignore)
            .require_git(config.require_git_to_read_vcsignore)
            .overrides(overrides)
            .follow_links(config.follow_links)
            // No need to check for supported platforms, option is unavailable on unsupported ones
            .same_file_system(config.one_file_system)
            .max_depth(config.max_depth);

        if config.read_fdignore {
            builder.add_custom_ignore_filename(".fdignore");
        }

        if config.read_global_ignore
            && let Ok(basedirs) = etcetera::choose_base_strategy()
        {
            let global_ignore_file = basedirs.config_dir().join("fd").join("ignore");
            if global_ignore_file.is_file() {
                let result = builder.add_ignore(global_ignore_file);
                match result {
                    Some(ignore::Error::Partial(_)) => (),
                    Some(err) => {
                        print_error!("Malformed pattern in global ignore file. {}.", err);
                    }
                    None => (),
                }
            }
        }

        for ignore_file in &config.ignore_files {
            let result = builder.add_ignore(ignore_file);
            match result {
                Some(ignore::Error::Partial(_)) => (),
                Some(err) => {
                    print_error!("Malformed pattern in custom ignore file. {}.", err);
                }
                None => (),
            }
        }

        for path in &paths[1..] {
            builder.add(path);
        }

        let walker = builder.threads(config.threads).build_parallel();
        Ok(walker)
    }

    /// Run the receiver work, either on this thread or a pool of background
    /// threads (for --exec).
    fn receive(&self, rx: Receiver<Batch>) -> ExitCode {
        let config = &self.config;

        // This will be set to `Some` if the `--exec` argument was supplied.
        if let Some(ref cmd) = config.command {
            if cmd.in_batch_mode() {
                exec::batch(rx.into_iter().flatten(), cmd, config)
            } else {
                thread::scope(|scope| {
                    // Each spawned job will store its thread handle in here.
                    let threads = config.threads;
                    let mut handles = Vec::with_capacity(threads);
                    for _ in 0..threads {
                        let rx = rx.clone();

                        // Spawn a job thread that will listen for and execute inputs.
                        let handle =
                            scope.spawn(|| exec::job(rx.into_iter().flatten(), cmd, config));

                        // Push the handle of the spawned thread into the vector for later joining.
                        handles.push(handle);
                    }
                    let exit_codes = handles.into_iter().map(|handle| handle.join().unwrap());
                    merge_exitcodes(exit_codes)
                })
            }
        } else {
            let stdout = io::stdout().lock();
            let stdout = io::BufWriter::new(stdout);

            ReceiverBuffer::new(self, rx, stdout).process()
        }
    }

    /// Spawn the sender threads.
    fn spawn_senders(&self, walker: WalkParallel, tx: Sender<Batch>) {
        walker.run(|| {
            let patterns = &self.patterns;
            let config = &self.config;
            let quit_flag = self.quit_flag.as_ref();

            let mut limit = 0x100;
            if let Some(cmd) = &config.command
                && !cmd.in_batch_mode()
                && config.threads > 1
            {
                // Evenly distribute work between multiple receivers
                limit = 1;
            }
            let mut tx = BatchSender::new(tx.clone(), limit);

            Box::new(move |entry| {
                if quit_flag.load(Ordering::Relaxed) {
                    return WalkState::Quit;
                }

                if let Ok(e) = &entry {
                    // If the entry is a directory that contains a
                    // "ignore contain" file", we want to skip this
                    // directory.
                    // Check the filetype first to avoid unnecessary
                    // syscalls.
                    if e.file_type().is_some_and(|t| t.is_dir()) {
                        let entry_path = e.path();
                        if config
                            .ignore_contain
                            .iter()
                            .any(|ic| entry_path.join(ic).exists())
                        {
                            return WalkState::Skip;
                        }
                    }
                    if e.depth() == 0 {
                        // Skip the root directory entry.
                        return WalkState::Continue;
                    }
                }
                let entry = match entry {
                    Ok(e) => DirEntry::normal(e),
                    Err(err) => match broken_symlink_from_err(err) {
                        Ok(entry) => entry,
                        Err(err) => {
                            return match tx.send(WorkerResult::Error(err)) {
                                Ok(_) => WalkState::Continue,
                                Err(_) => WalkState::Quit,
                            };
                        }
                    },
                };

                if let Some(min_depth) = config.min_depth
                    && entry.depth().is_none_or(|d| d < min_depth)
                {
                    return WalkState::Continue;
                }

                // Check the name first, since it doesn't require metadata
                let entry_path = entry.path();

                let search_str = search_str_for_entry(entry_path, config.full_path_base.as_deref());

                if !patterns.matches_path(&search_str) {
                    return WalkState::Continue;
                }

                // Filter out unwanted extensions.
                if let Some(ref exts_regex) = config.extensions {
                    if let Some(path_str) = entry_path.file_name() {
                        if !exts_regex.is_match(path_str.as_encoded_bytes()) {
                            return WalkState::Continue;
                        }
                    } else {
                        return WalkState::Continue;
                    }
                }

                // Filter out unwanted file types.
                if let Some(ref file_types) = config.file_types
                    && file_types.should_ignore(&entry)
                {
                    return WalkState::Continue;
                }

                #[cfg(unix)]
                {
                    if let Some(ref owner_constraint) = config.owner_constraint {
                        if let Some(metadata) = entry.metadata() {
                            if !owner_constraint.matches(metadata) {
                                return WalkState::Continue;
                            }
                        } else {
                            return WalkState::Continue;
                        }
                    }
                }

                // Filter out unwanted sizes if it is a file and we have been given size constraints.
                if !config.size_constraints.is_empty() {
                    if entry.file_type().is_some_and(|t| t.is_file()) {
                        if let Some(metadata) = entry.metadata() {
                            let file_size = metadata.len();
                            if config
                                .size_constraints
                                .iter()
                                .any(|sc| !sc.is_within(file_size))
                            {
                                return WalkState::Continue;
                            }
                        } else {
                            return WalkState::Continue;
                        }
                    } else {
                        return WalkState::Continue;
                    }
                }

                // Filter out unwanted modification times
                if !config.time_constraints.is_empty() {
                    let mut matched = false;
                    if let Some(metadata) = entry.metadata()
                        && let Ok(modified) = metadata.modified()
                    {
                        matched = config
                            .time_constraints
                            .iter()
                            .all(|tf| tf.applies_to(&modified));
                    }
                    if !matched {
                        return WalkState::Continue;
                    }
                }

                if config.is_printing()
                    && let Some(ls_colors) = &config.ls_colors
                {
                    // Compute colors in parallel
                    entry.style(ls_colors);
                }

                let send_result = tx.send(WorkerResult::Entry(entry));

                if send_result.is_err() {
                    return WalkState::Quit;
                }

                // Apply pruning.
                if config.prune {
                    return WalkState::Skip;
                }

                WalkState::Continue
            })
        });
    }

    /// Perform the recursive scan.
    fn scan(&self, paths: &[PathBuf]) -> Result<ExitCode> {
        let config = &self.config;
        let walker = self.build_walker(paths)?;

        if config.ls_colors.is_some() && config.is_printing() {
            let quit_flag = Arc::clone(&self.quit_flag);
            let interrupt_flag = Arc::clone(&self.interrupt_flag);

            ctrlc::set_handler(move || {
                quit_flag.store(true, Ordering::Relaxed);

                if interrupt_flag.fetch_or(true, Ordering::Relaxed) {
                    // Ctrl-C has been pressed twice, exit NOW
                    ExitCode::KilledBySigint.exit();
                }
            })
            .unwrap();
        }

        let (tx, rx) = bounded(2 * config.threads);

        let exit_code = thread::scope(|scope| {
            // Spawn the receiver thread(s)
            let receiver = scope.spawn(|| self.receive(rx));

            // Spawn the sender threads.
            self.spawn_senders(walker, tx);

            receiver.join().unwrap()
        });

        if self.interrupt_flag.load(Ordering::Relaxed) {
            Ok(ExitCode::KilledBySigint)
        } else {
            Ok(exit_code)
        }
    }
}

/// If `err` is for a broken symlink, create a broken symlink DirEntry,
/// otherwise, return the original error.
fn broken_symlink_from_err(mut err: ignore::Error) -> Result<DirEntry, ignore::Error> {
    use ignore::Error::*;
    let mut depth = None;
    let mut path = None;
    let mut current = &mut err;
    // Loop through the items in the chain, and extract the path and depth as we find them.
    // Then once we get to the (terminal) io error, check that it is for a broken symlink.
    loop {
        match current {
            WithPath { err, path: p } => {
                path = Some(p);
                current = err;
            }
            WithDepth { err, depth: d } => {
                depth = Some(*d);
                current = err;
            }
            Io(e) if e.kind() == io::ErrorKind::NotFound => {
                if let Some(path) = path
                    && path
                        .symlink_metadata()
                        .ok()
                        .is_some_and(|m| m.file_type().is_symlink())
                {
                    // Since we no longer need the original error, we can take the PathBuf of the
                    // path out of it.
                    return Ok(DirEntry::broken_symlink(mem::take(path), depth));
                } else {
                    // This is pretty unlikely.
                    return Err(err);
                }
            }
            // We don't care about Loop because that won't happen
            // for broken symlinks, and there are two paths involved
            // and we don't care about WithLineNumber because that only applies
            // to errors while parsing ignore files.
            _ => return Err(err),
        }
    }
}

fn search_str_for_entry<'a>(
    entry_path: &'a std::path::Path,
    full_path_base: Option<&std::path::Path>,
) -> Cow<'a, OsStr> {
    if let Some(cwd) = full_path_base {
        // If full_path_base is some, that means that we need to return
        // the absolute path
        if entry_path.is_absolute() {
            return Cow::Borrowed(entry_path.as_os_str());
        }
        let path = entry_path.strip_prefix(".").unwrap_or(entry_path);
        Cow::Owned(cwd.join(path).into())
    } else {
        match entry_path.file_name() {
            Some(filename) => Cow::Borrowed(filename),
            None => unreachable!(
                "Encountered file system entry without a file name. This should only \
                 happen for paths like 'foo/bar/..' or '/' which are not supposed to \
                 appear in a file system traversal."
            ),
        }
    }
}

/// Recursively scan the given search path for files / pathnames matching the patterns.
///
/// If the `--exec` argument was supplied, this will create a thread pool for executing
/// jobs in parallel from a given command line and the discovered paths. Otherwise, each
/// path will simply be written to standard output.
pub fn scan(paths: &[PathBuf], patterns: Patterns, config: Config) -> Result<ExitCode> {
    WorkerState::new(patterns, config).scan(paths)
}

#[cfg(test)]
mod tests {
    use super::search_str_for_entry;
    use std::path::{Path, PathBuf};

    #[test]
    fn search_str_for_entry_with_relative_path() {
        let full_path_base = Some(Path::new("/home/user"));
        assert_eq!(
            search_str_for_entry(Path::new("foo/bar"), full_path_base),
            PathBuf::from("/home/user/foo/bar")
        );
    }

    #[test]
    fn search_str_for_entry_strips_dot_prefix() {
        let full_path_base = Some(Path::new("/home/user"));
        assert_eq!(
            search_str_for_entry(Path::new("./foo/bar"), full_path_base),
            PathBuf::from("/home/user/foo/bar")
        );
    }

    #[test]
    fn search_str_for_entry_with_absolute_path() {
        let full_path_base = Some(Path::new("/home/user"));
        assert_eq!(
            search_str_for_entry(Path::new("/absolute/path"), full_path_base),
            PathBuf::from("/absolute/path")
        );
    }

    #[test]
    fn search_str_no_base_dir() {
        assert_eq!(
            search_str_for_entry(Path::new("./foo/bar"), None),
            PathBuf::from("bar")
        );
    }

    #[test]
    fn search_str_no_base_dir_with_plain_relative_path() {
        assert_eq!(
            search_str_for_entry(Path::new("foo/bar"), None),
            PathBuf::from("bar")
        );
    }

    #[test]
    fn search_str_no_base_dir_with_file_in_current_dir() {
        assert_eq!(
            search_str_for_entry(Path::new("foo"), None),
            PathBuf::from("foo")
        );
    }
}

#[cfg(test)]
mod batch_sender_a0ee07ef {
    use super::{Batch, BatchSender, WorkerResult};
    use crate::dir_entry::DirEntry;
    use crossbeam_channel::{Receiver, unbounded};
    use std::path::PathBuf;

    /// Build the kind of result the walker feeds into the sender for `name`.
    fn entry_worker_result(name: &str) -> WorkerResult {
        WorkerResult::Entry(DirEntry::broken_symlink(PathBuf::from(name), Some(1)))
    }

    /// The item's identity, so a batch can be compared with the input sequence.
    fn name_of(result: WorkerResult) -> String {
        match result {
            WorkerResult::Entry(entry) => entry.into_path().to_string_lossy().into_owned(),
            WorkerResult::Error(err) => panic!("unexpected walk error: {err}"),
        }
    }

    /// Take every batch the consumer can currently see, item by item.
    fn drain_batches(rx: &Receiver<Batch>) -> Vec<Vec<String>> {
        let mut batches = Vec::new();
        while let Ok(batch) = rx.try_recv() {
            batches.push(batch.into_iter().map(name_of).collect());
        }
        batches
    }

    #[test]
    fn items_below_the_limit_are_buffered_together_a0ee07ef() {
        let (tx, rx) = unbounded();
        let mut sender = BatchSender::new(tx, 4);

        // With a limit of 4, three items must all end up in the one batch the
        // sender has open: the sink is not handed a batch per item.
        for name in ["one", "two", "three"] {
            sender.send(entry_worker_result(name)).unwrap();
        }
        assert_eq!(
            drain_batches(&rx),
            vec![vec!["one", "two", "three"]],
            "items below the batch limit were delivered split up instead of buffered together"
        );

        // Reaching the limit delivers the buffered items at once, in order ...
        for name in ["four", "five", "six", "seven"] {
            sender.send(entry_worker_result(name)).unwrap();
        }
        assert_eq!(
            drain_batches(&rx),
            vec![vec!["four", "five", "six", "seven"]],
            "the items that reach the limit must be delivered together, in order"
        );

        // ... and an item arriving past the limit opens a new batch instead of
        // joining the full one, so batches stay bounded by the limit.
        sender.send(entry_worker_result("eight")).unwrap();
        assert_eq!(
            drain_batches(&rx),
            vec![vec!["eight"]],
            "an item after a full batch must start a new batch"
        );
    }

    #[test]
    fn items_are_grouped_into_batches_of_the_configured_limit_a0ee07ef() {
        let (tx, rx) = unbounded();
        let mut sender = BatchSender::new(tx, 4);

        let names: Vec<String> = (1..=10).map(|i| format!("item{i}")).collect();
        for name in &names {
            sender.send(entry_worker_result(name)).unwrap();
        }

        let batches = drain_batches(&rx);
        let sizes: Vec<usize> = batches.iter().map(Vec::len).collect();
        assert_eq!(
            sizes,
            vec![4, 4, 2],
            "10 items with a limit of 4 must arrive as batches of 4, 4 and 2, got {batches:?}"
        );

        let received: Vec<String> = batches.into_iter().flatten().collect();
        assert_eq!(
            received, names,
            "batching must preserve every item exactly once, in order"
        );
    }
}

#[cfg(test)]
mod batch_sender_1682fba2 {
    // Exercise how `BatchSender` groups worker results before they are handed to the
    // receiver: results are coalesced up to the configured capacity, a batch is released
    // once that capacity is reached, and no batch (other than a trailing partial one)
    // grows beyond it.
    use super::{Batch, BatchSender, WorkerResult};
    use crossbeam_channel::{Receiver, TryRecvError, bounded};
    use std::io;

    /// Build a distinguishable worker result for `n`.
    fn item(n: usize) -> WorkerResult {
        WorkerResult::Error(ignore::Error::Io(io::Error::other(n.to_string())))
    }

    /// Recover the number a result was built from with `item`.
    fn label(result: &WorkerResult) -> usize {
        match result {
            WorkerResult::Error(ignore::Error::Io(err)) => err
                .to_string()
                .parse()
                .expect("test payload should be a number"),
            _ => panic!("unexpected worker result"),
        }
    }

    /// Collect every batch that has been sent so far, as lists of item labels.
    fn drain(rx: &Receiver<Batch>) -> Vec<Vec<usize>> {
        let mut batches = Vec::new();
        loop {
            match rx.try_recv() {
                Ok(batch) => batches.push(batch.into_iter().map(|r| label(&r)).collect()),
                Err(TryRecvError::Empty) | Err(TryRecvError::Disconnected) => break,
            }
        }
        batches
    }

    #[test]
    fn batches_coalesce_up_to_capacity_1682fba2() {
        let (tx, rx) = bounded(64);
        let mut sender = BatchSender::new(tx, 4);

        for n in 0..4 {
            sender.send(item(n)).unwrap();
        }

        // The first four results fit into a single batch, in the order they were sent.
        assert_eq!(
            drain(&rx),
            vec![vec![0, 1, 2, 3]],
            "results below the capacity must be grouped together, not emitted one by one"
        );
    }

    #[test]
    fn full_batch_is_released_and_new_batch_started_1682fba2() {
        let (tx, rx) = bounded(64);
        let mut sender = BatchSender::new(tx, 4);

        for n in 0..5 {
            sender.send(item(n)).unwrap();
        }

        // The result right after a full batch opens the next one.
        assert_eq!(
            drain(&rx),
            vec![vec![0, 1, 2, 3], vec![4]],
            "a full batch is released and the next result starts a new batch"
        );
    }

    #[test]
    fn batches_do_not_exceed_capacity_1682fba2() {
        let (tx, rx) = bounded(64);
        let mut sender = BatchSender::new(tx, 3);

        for n in 0..9 {
            sender.send(item(n)).unwrap();
        }
        drop(sender);

        let batches = drain(&rx);
        assert!(
            batches.iter().all(|batch| batch.len() <= 3),
            "a batch must never hold more results than the capacity: {batches:?}"
        );
        assert_eq!(batches, vec![vec![0, 1, 2], vec![3, 4, 5], vec![6, 7, 8]]);
    }

    #[test]
    fn trailing_partial_batch_is_delivered_in_order_1682fba2() {
        let (tx, rx) = bounded(64);
        let mut sender = BatchSender::new(tx, 3);

        for n in 0..7 {
            sender.send(item(n)).unwrap();
        }
        drop(sender);

        let batches = drain(&rx);
        assert_eq!(
            batches.iter().map(Vec::len).collect::<Vec<_>>(),
            vec![3, 3, 1],
            "full batches followed by the remaining results: {batches:?}"
        );

        let delivered: Vec<usize> = batches.into_iter().flatten().collect();
        assert_eq!(
            delivered,
            (0..7).collect::<Vec<usize>>(),
            "every result must be delivered exactly once, in order"
        );
    }

    #[test]
    fn single_result_capacity_emits_each_result_right_away_1682fba2() {
        let (tx, rx) = bounded(64);
        let mut sender = BatchSender::new(tx, 1);

        for n in 0..3 {
            sender.send(item(n)).unwrap();
        }
        drop(sender);

        assert_eq!(
            drain(&rx),
            vec![vec![0], vec![1], vec![2]],
            "with a capacity of one every result is its own batch"
        );
    }
}

/// The receiver keeps the results of a quick search buffered so that it can print them in
/// path order. It may only switch to streaming once the buffer is full (or the buffering
/// deadline has passed), so a fast `fd` run over a small tree prints its matches sorted by
/// path instead of in the order the worker threads happened to find them.
#[cfg(test)]
mod receiver_buffer_5636ce21 {
    use super::{Batch, MAX_BUFFER_LENGTH, ReceiverBuffer, ReceiverMode, WorkerResult};
    use crate::config::Config;
    use crate::dir_entry::DirEntry;
    use crate::exit_codes::ExitCode;
    use crossbeam_channel::bounded;
    use std::path::PathBuf;
    use std::sync::atomic::AtomicBool;
    use std::time::{Duration, Instant};

    /// A configuration that prints plain paths: no command, no colors, `./` stripped.
    fn printing_config_5636ce21() -> Config {
        Config {
            full_path_base: None,
            ignore_hidden: false,
            read_fdignore: false,
            read_parent_ignore: false,
            read_vcsignore: false,
            require_git_to_read_vcsignore: false,
            read_global_ignore: false,
            follow_links: false,
            one_file_system: false,
            null_separator: false,
            max_depth: None,
            min_depth: None,
            prune: false,
            threads: 1,
            quiet: false,
            max_buffer_time: Some(Duration::from_secs(60)),
            ls_colors: None,
            interactive_terminal: false,
            file_types: None,
            extensions: None,
            format: None,
            command: None,
            batch_size: 0,
            exclude_patterns: Vec::new(),
            ignore_files: Vec::new(),
            size_constraints: Vec::new(),
            time_constraints: Vec::new(),
            #[cfg(unix)]
            owner_constraint: None,
            show_filesystem_errors: false,
            path_separator: None,
            actual_path_separator: "/".to_string(),
            max_results: None,
            strip_cwd_prefix: false,
            hyperlink: false,
            ignore_contain: Vec::new(),
        }
    }

    /// The entries a walk would report for `path`. The printed representation is just the
    /// path, so the entry is built without touching the filesystem.
    fn entry_5636ce21(path: &str) -> DirEntry {
        DirEntry::broken_symlink(PathBuf::from(path), Some(1))
    }

    /// Push `paths`, in the order the worker threads discovered them, through a receiver
    /// buffer the way a parallel walk does, and return what it printed to the user.
    fn printed_output_5636ce21(batches: &[&[&str]]) -> String {
        let (tx, rx) = bounded(batches.len().max(1));
        for paths in batches {
            let batch = Batch::new();
            let mut items = batch.lock();
            items
                .as_mut()
                .expect("a fresh batch still holds its items")
                .extend(paths.iter().map(|path| WorkerResult::Entry(entry_5636ce21(path))));
            drop(items);
            tx.send(batch).expect("the receiver accepts the batch");
        }
        // The walk is over: nothing else will be sent.
        drop(tx);

        let quit_flag = AtomicBool::new(false);
        let interrupt_flag = AtomicBool::new(false);
        let config = printing_config_5636ce21();
        let mut receiver = ReceiverBuffer {
            config: &config,
            quit_flag: &quit_flag,
            interrupt_flag: &interrupt_flag,
            rx,
            stdout: Vec::<u8>::new(),
            mode: ReceiverMode::Buffering,
            deadline: Instant::now() + Duration::from_secs(60),
            buffer: Vec::with_capacity(MAX_BUFFER_LENGTH),
            num_results: 0,
        };

        let exit_code = receiver.process();
        assert_eq!(
            exit_code,
            ExitCode::Success,
            "a search whose results all arrived must exit successfully"
        );
        String::from_utf8(receiver.stdout).expect("printed paths are valid UTF-8")
    }

    /// Every match of a quick search is printed exactly once, sorted by path, no matter
    /// which worker reported it first.
    #[test]
    fn quick_search_prints_matches_in_path_order_5636ce21() {
        let output = printed_output_5636ce21(&[
            &["walkbuf5636ce21/mm", "walkbuf5636ce21/zz"],
            &["walkbuf5636ce21/bb"],
            &["walkbuf5636ce21/aa"],
        ]);

        assert_eq!(
            output,
            "walkbuf5636ce21/aa\nwalkbuf5636ce21/bb\nwalkbuf5636ce21/mm\nwalkbuf5636ce21/zz\n",
            "a quick search must print every match exactly once, in path order"
        );
    }
}

#[cfg(test)]
mod receiver_buffer_f383b7b9 {
    use super::{
        Batch, DirEntry, MAX_BUFFER_LENGTH, ReceiverBuffer, ReceiverMode, WorkerResult,
        WorkerState,
    };
    use crate::config::Config;
    use crate::exit_codes::ExitCode;
    use crate::patterns::MatchAll;
    use crossbeam_channel::bounded;
    use std::path::PathBuf;

    fn test_config() -> Config {
        Config {
            full_path_base: None,
            ignore_hidden: true,
            read_fdignore: true,
            read_parent_ignore: true,
            read_vcsignore: true,
            require_git_to_read_vcsignore: true,
            read_global_ignore: false,
            follow_links: false,
            one_file_system: false,
            null_separator: false,
            max_depth: None,
            min_depth: None,
            prune: false,
            threads: 1,
            quiet: false,
            max_buffer_time: None,
            ls_colors: None,
            interactive_terminal: false,
            file_types: None,
            extensions: None,
            format: None,
            command: None,
            batch_size: 0,
            exclude_patterns: Vec::new(),
            ignore_files: Vec::new(),
            size_constraints: Vec::new(),
            time_constraints: Vec::new(),
            #[cfg(unix)]
            owner_constraint: None,
            show_filesystem_errors: false,
            path_separator: None,
            actual_path_separator: std::path::MAIN_SEPARATOR.to_string(),
            max_results: None,
            strip_cwd_prefix: false,
            hyperlink: false,
            ignore_contain: Vec::new(),
        }
    }

    fn batch_with_reversed_entries(count: usize) -> Batch {
        let batch = Batch::new();
        {
            let mut guard = batch.lock();
            let items = guard.as_mut().unwrap();
            for index in (0..count).rev() {
                items.push(WorkerResult::Entry(DirEntry::broken_symlink(
                    PathBuf::from(format!("entry_{index:04}")),
                    Some(1),
                )));
            }
        }
        batch
    }

    fn expected_output(count: usize, reversed: bool) -> String {
        let indices: Box<dyn Iterator<Item = usize>> = if reversed {
            Box::new((0..count).rev())
        } else {
            Box::new(0..count)
        };
        indices
            .map(|index| format!("entry_{index:04}\n"))
            .collect()
    }

    fn receiver_with_entries(count: usize) -> ReceiverBuffer<'static, Vec<u8>> {
        let state: &'static WorkerState = Box::leak(Box::new(WorkerState::new(
            Box::new(MatchAll),
            test_config(),
        )));
        let (tx, rx) = bounded(1);
        tx.send(batch_with_reversed_entries(count)).unwrap();
        drop(tx);
        ReceiverBuffer::new(state, rx, Vec::new())
    }

    #[test]
    fn receiver_buffer_keeps_buffering_at_capacity_f383b7b9() {
        let mut buffer = receiver_with_entries(MAX_BUFFER_LENGTH);
        assert!(buffer.poll().is_ok());

        // Reaching the capacity exactly must not start streaming yet: the
        // results are still buffered so they can be sorted when the walk ends.
        assert!(matches!(buffer.mode, ReceiverMode::Buffering));
        assert_eq!(buffer.buffer.len(), MAX_BUFFER_LENGTH);
        assert_eq!(buffer.num_results, MAX_BUFFER_LENGTH);
        assert!(buffer.stdout.is_empty());

        assert!(matches!(buffer.poll(), Err(ExitCode::Success)));
        assert_eq!(
            String::from_utf8(buffer.stdout).unwrap(),
            expected_output(MAX_BUFFER_LENGTH, false)
        );
    }

    #[test]
    fn receiver_buffer_keeps_buffering_below_capacity_f383b7b9() {
        let count = MAX_BUFFER_LENGTH - 1;
        let mut buffer = receiver_with_entries(count);
        assert!(buffer.poll().is_ok());

        assert!(matches!(buffer.mode, ReceiverMode::Buffering));
        assert_eq!(buffer.buffer.len(), count);
        assert_eq!(buffer.num_results, count);
        assert!(buffer.stdout.is_empty());

        assert!(matches!(buffer.poll(), Err(ExitCode::Success)));
        assert_eq!(
            String::from_utf8(buffer.stdout).unwrap(),
            expected_output(count, false)
        );
    }

    #[test]
    fn receiver_buffer_streams_above_capacity_f383b7b9() {
        let count = MAX_BUFFER_LENGTH + 1;
        let mut buffer = receiver_with_entries(count);
        assert!(buffer.poll().is_ok());

        // One entry past the capacity must switch to streaming and emit all
        // buffered entries in arrival order.
        assert!(matches!(buffer.mode, ReceiverMode::Streaming));
        assert!(buffer.buffer.is_empty());
        assert_eq!(buffer.num_results, count);
        assert_eq!(
            String::from_utf8(buffer.stdout.clone()).unwrap(),
            expected_output(count, true)
        );

        assert!(matches!(buffer.poll(), Err(ExitCode::Success)));
        assert_eq!(
            String::from_utf8(buffer.stdout).unwrap(),
            expected_output(count, true)
        );
    }
}


#[cfg(test)]
mod receiver_buffer_flush_threshold_e630ea67 {
    use super::{Batch, MAX_BUFFER_LENGTH, ReceiverBuffer, WorkerResult, WorkerState};
    use crate::config::Config;
    use crate::dir_entry::DirEntry;
    use crate::patterns::{PatternType, build_patterns};
    use crossbeam_channel::bounded;
    use std::path::PathBuf;
    use std::time::Duration;

    /// A plain, piped, uncolored configuration: every result reaches the writer as
    /// `<path>\n`, in whatever order the receiver hands it over.
    fn plain_config_e630ea67() -> Config {
        Config {
            full_path_base: None,
            ignore_hidden: true,
            read_fdignore: true,
            read_parent_ignore: true,
            read_vcsignore: true,
            require_git_to_read_vcsignore: true,
            read_global_ignore: true,
            follow_links: false,
            one_file_system: false,
            null_separator: false,
            max_depth: None,
            min_depth: None,
            prune: false,
            threads: 1,
            quiet: false,
            // The sender is always closed before the receiver runs, so the
            // buffering deadline is never the thing that ends the search.
            max_buffer_time: Some(Duration::from_secs(60)),
            ls_colors: None,
            interactive_terminal: false,
            file_types: None,
            extensions: None,
            format: None,
            command: None,
            batch_size: 0,
            exclude_patterns: Vec::new(),
            ignore_files: Vec::new(),
            size_constraints: Vec::new(),
            time_constraints: Vec::new(),
            #[cfg(unix)]
            owner_constraint: None,
            show_filesystem_errors: false,
            path_separator: None,
            actual_path_separator: std::path::MAIN_SEPARATOR.to_string(),
            max_results: None,
            strip_cwd_prefix: false,
            hyperlink: false,
            ignore_contain: Vec::new(),
        }
    }

    fn entry_e630ea67(name: &str) -> DirEntry {
        DirEntry::broken_symlink(PathBuf::from(name), Some(1))
    }

    /// Names in strictly descending order, so that sorting them visibly changes
    /// the order in which they are handed to the terminal.
    fn descending_names_e630ea67(count: usize) -> Vec<String> {
        (0..count)
            .rev()
            .map(|i| format!("results/entry-{i:04}"))
            .collect()
    }

    fn ascending_names_e630ea67(count: usize) -> Vec<String> {
        (0..count)
            .map(|i| format!("results/entry-{i:04}"))
            .collect()
    }

    /// Run the receiver over exactly the given results, arriving in the given
    /// order, and return the lines it printed. This is what fd does when the
    /// search finishes quickly enough for the results to be buffered.
    fn printed_lines_e630ea67(names: &[String]) -> Vec<String> {
        let state = WorkerState::new(
            build_patterns(Vec::new(), PatternType::Glob, false).expect("match-all patterns"),
            plain_config_e630ea67(),
        );
        let (tx, rx) = bounded(4);

        let batch = Batch::new();
        {
            let mut items = batch.lock();
            let items = items.as_mut().expect("a freshly created batch is empty");
            items.extend(names.iter().map(|name| {
                WorkerResult::Entry(entry_e630ea67(name))
            }));
        }
        tx.send(batch).expect("receiver is still connected");
        // The search is over: the channel disconnects and the receiver drains it.
        drop(tx);

        let mut receiver = ReceiverBuffer::new(&state, rx, Vec::new());
        while receiver.poll().is_ok() {}

        let ReceiverBuffer { stdout, .. } = receiver;
        let text = String::from_utf8(stdout).expect("printed output is valid UTF-8");
        text.lines().map(str::to_string).collect()
    }

    /// A result set that fits exactly in the internal buffer is still sorted, so
    /// the user gets a sorted listing whenever the search was fast enough. The
    /// buffer may only be flushed once it has grown past its maximum length.
    #[test]
    fn results_filling_the_buffer_exactly_are_sorted_e630ea67() {
        let names = descending_names_e630ea67(MAX_BUFFER_LENGTH);
        let printed = printed_lines_e630ea67(&names);

        assert_eq!(
            printed.len(),
            MAX_BUFFER_LENGTH,
            "every result must be printed exactly once"
        );
        assert_eq!(
            printed,
            ascending_names_e630ea67(MAX_BUFFER_LENGTH),
            "a search that fits in the buffer must report results in sorted order, \
             but {} results were printed in the order they arrived",
            printed.len()
        );
    }

    /// Guard: once there are more results than the buffer holds, fd streams them
    /// in arrival order instead of sorting. This passes with and without the
    /// mutation, and pins the boundary at `> MAX_BUFFER_LENGTH`.
    #[test]
    fn results_beyond_the_buffer_are_streamed_in_arrival_order_e630ea67() {
        let count = MAX_BUFFER_LENGTH + 1;
        let names = descending_names_e630ea67(count);
        let printed = printed_lines_e630ea67(&names);

        assert_eq!(printed.len(), count, "every result must be printed exactly once");
        assert_eq!(
            printed, names,
            "results beyond the buffer limit must be streamed in arrival order"
        );
    }

    /// Guard: small result sets are sorted too, so the sorting assertion above is
    /// about the buffer boundary rather than about sorting being broken.
    #[test]
    fn small_result_set_is_sorted_e630ea67() {
        let names = descending_names_e630ea67(3);
        let printed = printed_lines_e630ea67(&names);

        assert_eq!(
            printed,
            vec![
                String::from("results/entry-0000"),
                String::from("results/entry-0001"),
                String::from("results/entry-0002"),
            ]
        );
    }
}

#[cfg(test)]
mod receiver_buffer_flush_55d2950e {
    use std::cell::RefCell;
    use std::io::{self, Write};
    use std::path::PathBuf;
    use std::rc::Rc;
    use std::sync::atomic::AtomicBool;
    use std::time::{Duration, Instant};

    use crossbeam_channel::{Receiver, Sender, bounded};

    use super::{Batch, MAX_BUFFER_LENGTH, ReceiverBuffer, ReceiverMode, WorkerResult};
    use crate::config::Config;
    use crate::dir_entry::DirEntry;
    use crate::exit_codes::ExitCode;

    /// A stdout stand-in that behaves like a pipe: what is written stays in an
    /// internal buffer, and only a flush releases it to the consumer.
    struct PipeStdout55d2950e {
        pending: Vec<u8>,
        visible: Rc<RefCell<Vec<u8>>>,
    }

    impl Write for PipeStdout55d2950e {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            self.pending.extend_from_slice(buf);
            Ok(buf.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            self.visible.borrow_mut().extend_from_slice(&self.pending);
            self.pending.clear();
            Ok(())
        }
    }

    /// Everything a `ReceiverBuffer` needs, plus the consumer-side view of stdout.
    struct Harness55d2950e {
        config: Config,
        quit_flag: AtomicBool,
        interrupt_flag: AtomicBool,
        visible: Rc<RefCell<Vec<u8>>>,
        tx: Sender<Batch>,
        rx: Receiver<Batch>,
    }

    /// A configuration for a plain, uncolored, non-quiet run.
    fn config_55d2950e() -> Config {
        Config {
            full_path_base: None,
            ignore_hidden: true,
            read_fdignore: true,
            read_parent_ignore: true,
            read_vcsignore: true,
            require_git_to_read_vcsignore: false,
            read_global_ignore: false,
            follow_links: false,
            one_file_system: false,
            null_separator: false,
            max_depth: None,
            min_depth: None,
            prune: false,
            threads: 1,
            quiet: false,
            max_buffer_time: None,
            ls_colors: None,
            interactive_terminal: false,
            file_types: None,
            extensions: None,
            format: None,
            command: None,
            batch_size: 0,
            exclude_patterns: Vec::new(),
            ignore_files: Vec::new(),
            size_constraints: Vec::new(),
            time_constraints: Vec::new(),
            #[cfg(unix)]
            owner_constraint: None,
            show_filesystem_errors: false,
            path_separator: None,
            actual_path_separator: std::path::MAIN_SEPARATOR.to_string(),
            max_results: None,
            strip_cwd_prefix: false,
            hyperlink: false,
            ignore_contain: Vec::new(),
        }
    }

    fn harness_55d2950e() -> Harness55d2950e {
        let (tx, rx) = bounded::<Batch>(4);
        Harness55d2950e {
            config: config_55d2950e(),
            quit_flag: AtomicBool::new(false),
            interrupt_flag: AtomicBool::new(false),
            visible: Rc::new(RefCell::new(Vec::new())),
            tx,
            rx,
        }
    }

    impl Harness55d2950e {
        /// A receiver buffer in the requested mode, writing into the pipe stand-in.
        fn receiver_buffer_55d2950e(&self, mode: ReceiverMode) -> ReceiverBuffer<'_, PipeStdout55d2950e> {
            ReceiverBuffer {
                config: &self.config,
                quit_flag: &self.quit_flag,
                interrupt_flag: &self.interrupt_flag,
                rx: self.rx.clone(),
                stdout: PipeStdout55d2950e {
                    pending: Vec::new(),
                    visible: Rc::clone(&self.visible),
                },
                mode,
                // Far in the future: the buffering deadline never fires during a test,
                // so the outcome depends only on what the queue holds.
                deadline: Instant::now() + Duration::from_secs(600),
                buffer: Vec::with_capacity(MAX_BUFFER_LENGTH),
                num_results: 0,
            }
        }

        /// What the consumer of stdout has received so far.
        fn visible_55d2950e(&self) -> String {
            String::from_utf8(self.visible.borrow().clone()).expect("output is valid UTF-8")
        }
    }

    fn entry_55d2950e(name: &str) -> DirEntry {
        DirEntry::broken_symlink(PathBuf::from("listing").join(name), Some(1))
    }

    /// One batch of worker results, as the sender threads hand them over.
    fn batch_55d2950e(names: &[&str]) -> Batch {
        let batch = Batch::new();
        {
            let mut items = batch.lock();
            let entries = items.as_mut().expect("a fresh batch holds its item vector");
            for name in names {
                entries.push(WorkerResult::Entry(entry_55d2950e(name)));
            }
        }
        batch
    }

    /// The output fd prints for `names`, one line per entry, in the given order.
    fn expected_55d2950e(names: &[&str]) -> String {
        names
            .iter()
            .map(|name| format!("{}\n", entry_55d2950e(name).path().display()))
            .collect()
    }

    #[test]
    fn streaming_publishes_a_drained_batch_55d2950e() {
        let harness = harness_55d2950e();
        let mut receiver = harness.receiver_buffer_55d2950e(ReceiverMode::Streaming);

        let names = ["alpha.txt", "beta.txt", "gamma.txt"];
        harness
            .tx
            .send(batch_55d2950e(&names))
            .expect("the receiver is still listening");

        // The batch is already queued, so this poll receives it and finds the queue
        // empty afterwards: the entries must reach the consumer before the search
        // ends, not sit in the output buffer until some later flush.
        assert!(receiver.poll().is_ok(), "poll of a queued batch must succeed");

        assert_eq!(
            harness.visible_55d2950e(),
            expected_55d2950e(&names),
            "streaming output must be flushed once the receiver queue drains"
        );
    }

    #[test]
    fn streaming_publishes_complete_stream_in_order_55d2950e() {
        let harness = harness_55d2950e();
        let mut receiver = harness.receiver_buffer_55d2950e(ReceiverMode::Streaming);

        let first = ["facade.txt", "galley.txt"];
        let second = ["harbor.txt", "ingot.txt"];
        harness
            .tx
            .send(batch_55d2950e(&first))
            .expect("the receiver is still listening");
        harness
            .tx
            .send(batch_55d2950e(&second))
            .expect("the receiver is still listening");

        // First poll: work is still queued after this batch, so output may wait.
        assert!(receiver.poll().is_ok(), "poll of the first batch must succeed");
        // Second poll: the queue is empty now, so everything printed so far is released.
        assert!(receiver.poll().is_ok(), "poll of the second batch must succeed");

        let all = [first[0], first[1], second[0], second[1]];
        assert_eq!(
            harness.visible_55d2950e(),
            expected_55d2950e(&all),
            "the stream must contain every entry exactly once, in the order received"
        );
        assert_eq!(
            harness.visible_55d2950e().lines().count(),
            all.len(),
            "no entry may be duplicated or truncated across flush boundaries"
        );

        // Ending the walk must not repeat anything that was already handed over.
        let exit = receiver.stop();
        assert!(
            matches!(exit, Err(ExitCode::Success)),
            "a completed streaming walk reports success"
        );
        assert_eq!(
            harness.visible_55d2950e(),
            expected_55d2950e(&all),
            "finishing the walk must not print the entries a second time"
        );
    }

    // Control: while buffering for a sorted output, entries are held in memory and
    // nothing is printed yet. This holds (and passes) whether or not the check
    // under test is inverted, so it shows what the flushing path is compared against.
    #[test]
    fn buffering_holds_entries_until_the_search_finishes_55d2950e() {
        let harness = harness_55d2950e();
        let mut receiver = harness.receiver_buffer_55d2950e(ReceiverMode::Buffering);

        let names = ["cobalt.txt", "amber.txt"];
        harness
            .tx
            .send(batch_55d2950e(&names))
            .expect("the receiver is still listening");

        assert!(receiver.poll().is_ok(), "poll of a queued batch must succeed");
        assert_eq!(
            harness.visible_55d2950e(),
            "",
            "while buffering for sorting, nothing is written to the consumer yet"
        );

        // A walk that finishes inside the buffering window prints its results sorted.
        let exit = receiver.stop();
        assert!(
            matches!(exit, Err(ExitCode::Success)),
            "a completed buffered walk reports success"
        );
        assert_eq!(
            harness.visible_55d2950e(),
            expected_55d2950e(&["amber.txt", "cobalt.txt"]),
            "buffered entries must be printed in sorted order once the walk ends"
        );
    }
}

/// Tests for the flush discipline of `ReceiverBuffer::poll`: results that are
/// already queued in the channel must be written out before the output stream
/// is flushed, and nothing may be written or flushed while the walk is still
/// buffering results for sorting.
///
/// The mutation replaced the `&&` in the "flush before waiting" guard with a
/// `||`, so it flushes when only one of the two conditions holds: while the walk
/// is still buffering, and in streaming mode while more results are queued.
#[cfg(test)]
mod receiver_flush_bbe5e1bf {
    use super::*;

    use clap::{CommandFactory, FromArgMatches};
    use crossbeam_channel::bounded;
    use std::cell::RefCell;
    use std::rc::Rc;

    use crate::cli::Opts;
    use crate::patterns::{PatternType, build_patterns};

    /// One thing the receiver buffer did to its output stream.
    #[derive(Debug, Clone, PartialEq, Eq)]
    enum SinkEvent {
        Wrote(String),
        Flushed,
    }

    /// An output stream that records every write and every flush, in order.
    #[derive(Clone, Default)]
    struct RecordingSink {
        events: Rc<RefCell<Vec<SinkEvent>>>,
    }

    impl RecordingSink {
        fn events(&self) -> Vec<SinkEvent> {
            self.events.borrow().clone()
        }

        /// Everything that was written to the stream, in order.
        fn output(&self) -> String {
            self.events()
                .into_iter()
                .filter_map(|event| match event {
                    SinkEvent::Wrote(text) => Some(text),
                    SinkEvent::Flushed => None,
                })
                .collect()
        }

        fn flush_count(&self) -> usize {
            self.events()
                .into_iter()
                .filter(|event| *event == SinkEvent::Flushed)
                .count()
        }
    }

    impl Write for RecordingSink {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            self.events.borrow_mut().push(SinkEvent::Wrote(
                String::from_utf8_lossy(buf).into_owned(),
            ));
            Ok(buf.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            self.events.borrow_mut().push(SinkEvent::Flushed);
            Ok(())
        }
    }

    /// The configuration `fd` builds for a plain, uncolored, non-interactive run.
    fn default_config() -> Config {
        let opts = Opts::from_arg_matches(
            &Opts::command().get_matches_from(["fd", "--color", "never"]),
        )
        .expect("the default command line should parse");
        crate::construct_config(opts).expect("the default configuration should be constructible")
    }

    fn batch_of(paths: &[&str]) -> Batch {
        let batch = Batch::new();
        {
            let mut items = batch.lock();
            let items = items.as_mut().expect("a fresh batch still holds its items");
            for path in paths {
                items.push(WorkerResult::Entry(DirEntry::broken_symlink(
                    PathBuf::from(path),
                    Some(1),
                )));
            }
        }
        batch
    }

    fn receiver_buffer_with<'a>(
        state: &'a WorkerState,
        rx: Receiver<Batch>,
        sink: &RecordingSink,
    ) -> ReceiverBuffer<'a, RecordingSink> {
        ReceiverBuffer::new(state, rx, sink.clone())
    }

    #[test]
    fn streaming_writes_queued_results_before_flushing_bbe5e1bf() {
        let patterns =
            build_patterns(vec![], PatternType::Glob, false).expect("patterns should build");
        let state = WorkerState::new(patterns, default_config());

        // Two batches are queued, so after the first one is processed the
        // channel still has work waiting for us.
        let (tx, rx) = bounded(2);
        tx.send(batch_of(&["first_bbe5e1bf"]))
            .expect("the first batch should be queued");
        tx.send(batch_of(&["second_bbe5e1bf"]))
            .expect("the second batch should be queued");

        let sink = RecordingSink::default();
        let mut buffer = receiver_buffer_with(&state, rx, &sink);
        buffer.mode = ReceiverMode::Streaming;

        // The first result reaches the stream, but the stream must not be
        // flushed yet: the walker still has a result waiting in the queue, and
        // output is only pushed out once the queue has been drained.
        assert_eq!(buffer.poll(), Ok(()));
        assert_eq!(sink.output(), "first_bbe5e1bf\n");
        assert_eq!(
            sink.flush_count(),
            0,
            "output must not be flushed while more results are queued, got {:?}",
            sink.events()
        );

        // Draining the queue emits the remaining result and flushes once, at
        // the end, so a reader of the pipe sees every result before the flush.
        assert_eq!(buffer.poll(), Ok(()));
        assert_eq!(sink.output(), "first_bbe5e1bf\nsecond_bbe5e1bf\n");
        assert_eq!(sink.flush_count(), 1);
        assert_eq!(
            sink.events().last(),
            Some(&SinkEvent::Flushed),
            "the flush must happen after the last result, got {:?}",
            sink.events()
        );
    }

    #[test]
    fn buffering_writes_nothing_and_flushes_nothing_bbe5e1bf() {
        let patterns =
            build_patterns(vec![], PatternType::Glob, false).expect("patterns should build");
        let state = WorkerState::new(patterns, default_config());

        let (tx, rx) = bounded(2);
        tx.send(batch_of(&["buffered_bbe5e1bf"]))
            .expect("the batch should be queued");

        let sink = RecordingSink::default();
        let mut buffer = receiver_buffer_with(&state, rx, &sink);

        // A result is available, but the walker is still buffering results so
        // that they can be sorted. Nothing may reach the stream yet - and in
        // particular the empty stream must not be flushed.
        assert_eq!(buffer.poll(), Ok(()));
        assert!(
            sink.events().is_empty(),
            "nothing may be written or flushed while results are still buffered, got {:?}",
            sink.events()
        );

        // Ending the walk releases the buffered result exactly once, followed
        // by a single flush.
        drop(tx);
        assert_eq!(buffer.poll(), Err(ExitCode::Success));
        assert_eq!(sink.output(), "buffered_bbe5e1bf\n");
        assert_eq!(sink.flush_count(), 1);
    }
}

#[cfg(test)]
mod receiver_print_write_errors_02780312 {
    use super::{Batch, ReceiverBuffer, ReceiverMode};
    use crate::cli::Opts;
    use crate::config::Config;
    use crate::dir_entry::DirEntry;
    use crate::exit_codes::ExitCode;
    use clap::Parser;
    use crossbeam_channel::bounded;
    use std::io::{self, Write};
    use std::path::PathBuf;
    use std::sync::atomic::AtomicBool;
    use std::time::Instant;

    /// A writer that fails every write with a given error kind and records how
    /// often it was asked to write.
    struct FailingWriter {
        kind: io::ErrorKind,
        writes: usize,
    }

    impl FailingWriter {
        fn new(kind: io::ErrorKind) -> Self {
            Self { kind, writes: 0 }
        }
    }

    impl Write for FailingWriter {
        fn write(&mut self, _buf: &[u8]) -> io::Result<usize> {
            self.writes += 1;
            Err(io::Error::new(self.kind, "simulated write failure"))
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    /// The configuration fd builds for a plain, uncolored invocation.
    fn default_config() -> Config {
        crate::construct_config(Opts::parse_from(["fd", "--color", "never"]))
            .expect("the default fd configuration can be built")
    }

    fn receiver<'a>(
        config: &'a Config,
        quit_flag: &'a AtomicBool,
        interrupt_flag: &'a AtomicBool,
        stdout: FailingWriter,
    ) -> ReceiverBuffer<'a, FailingWriter> {
        // The channel is only needed to build the receiver; `print` never reads
        // from it.
        let (_tx, rx) = bounded::<Batch>(1);
        ReceiverBuffer {
            config,
            quit_flag,
            interrupt_flag,
            rx,
            stdout,
            mode: ReceiverMode::Buffering,
            deadline: Instant::now(),
            buffer: Vec::new(),
            num_results: 0,
        }
    }

    /// Writing a result to an output stream that fails for a reason other than
    /// a closed pipe (a full disk, for instance) is a real error: fd has lost
    /// output the user asked for, so it must report the failure and exit with a
    /// general error instead of silently succeeding.
    #[test]
    fn print_reports_non_pipe_write_failure_02780312() {
        let config = default_config();
        let quit_flag = AtomicBool::new(false);
        let interrupt_flag = AtomicBool::new(false);
        let mut buffer = receiver(
            &config,
            &quit_flag,
            &interrupt_flag,
            FailingWriter::new(io::ErrorKind::Other),
        );

        let entry = DirEntry::broken_symlink(PathBuf::from("printed-entry"), None);
        let result = buffer.print(&entry);

        assert_eq!(
            buffer.stdout.writes, 1,
            "the entry should have been written to the output stream"
        );
        assert_eq!(
            result,
            Err(ExitCode::GeneralError),
            "a failed write must be reported as a general error"
        );
    }

    /// A closed output pipe (as in `fd | head`) means the consumer is gone: fd
    /// must stop quietly with a success status rather than treating it as an
    /// error.
    #[test]
    fn print_ignores_broken_pipe_02780312() {
        let config = default_config();
        let quit_flag = AtomicBool::new(false);
        let interrupt_flag = AtomicBool::new(false);
        let mut buffer = receiver(
            &config,
            &quit_flag,
            &interrupt_flag,
            FailingWriter::new(io::ErrorKind::BrokenPipe),
        );

        let entry = DirEntry::broken_symlink(PathBuf::from("printed-entry"), None);
        let result = buffer.print(&entry);

        assert_eq!(
            buffer.stdout.writes, 1,
            "the entry should have been written to the output stream"
        );
        assert_eq!(
            result,
            Ok(()),
            "a broken pipe must not turn into an error exit"
        );
    }
}

/// `ReceiverBuffer::stop` is what turns a finished walk into a process exit status:
/// with `--quiet` it must report "results found" exactly when the walk produced at
/// least one entry (exit code 0) and "no results" when it produced none (exit code
/// 1). That is the whole point of `fd --quiet` / `fd --has-results`, so the boundary
/// between "some results" and "no results" has to be on the right side.
#[cfg(test)]
mod quiet_stop_boundary_0a954ae2 {
    use crossbeam_channel::bounded;

    use super::{Batch, ReceiverBuffer, WorkerState};
    use crate::config::Config;
    use crate::exit_codes::ExitCode;
    use crate::patterns::{MatchAll, Patterns};

    /// A `Config` for the simplest possible walk (match everything, no ignores, no
    /// filters, no output modes other than `quiet`).
    fn quiet_config(quiet: bool) -> Config {
        Config {
            full_path_base: None,
            ignore_hidden: false,
            read_fdignore: false,
            read_parent_ignore: false,
            read_vcsignore: false,
            require_git_to_read_vcsignore: false,
            read_global_ignore: false,
            follow_links: false,
            one_file_system: false,
            null_separator: false,
            max_depth: None,
            min_depth: None,
            prune: false,
            threads: 1,
            quiet,
            max_buffer_time: None,
            ls_colors: None,
            interactive_terminal: false,
            file_types: None,
            extensions: None,
            format: None,
            command: None,
            batch_size: 0,
            exclude_patterns: Vec::new(),
            ignore_files: Vec::new(),
            size_constraints: Vec::new(),
            time_constraints: Vec::new(),
            #[cfg(unix)]
            owner_constraint: None,
            show_filesystem_errors: false,
            path_separator: None,
            actual_path_separator: std::path::MAIN_SEPARATOR.to_string(),
            max_results: None,
            strip_cwd_prefix: true,
            hyperlink: false,
            ignore_contain: Vec::new(),
        }
    }

    fn state_with_quiet(quiet: bool) -> WorkerState {
        let patterns: Patterns = Box::new(MatchAll);
        WorkerState::new(patterns, quiet_config(quiet))
    }

    /// A receiver buffer belonging to a walk that has already finished (the result
    /// channel is closed and dropped) and that saw `num_results` matching entries.
    fn finished_receiver<'a>(
        state: &'a WorkerState,
        num_results: usize,
    ) -> ReceiverBuffer<'a, Vec<u8>> {
        let (tx, rx) = bounded::<Batch>(1);
        drop(tx);

        let mut receiver = ReceiverBuffer::new(state, rx, Vec::new());
        receiver.num_results = num_results;
        receiver
    }

    /// `fd --quiet` must succeed (exit code 0) when the search found something, even
    /// though the receiver thread only stops once the walk is over.
    #[test]
    fn finished_quiet_walk_with_matches_reports_results_0a954ae2() {
        let state = state_with_quiet(true);
        let mut receiver = finished_receiver(&state, 3);

        let outcome = receiver.stop().unwrap_err();

        assert_eq!(
            outcome,
            ExitCode::HasResults(true),
            "a quiet walk that produced matches must report that results were found"
        );
        assert_eq!(
            i32::from(outcome),
            0,
            "fd --quiet must exit with 0 when at least one entry matched"
        );
    }

    /// The other side of the same boundary: a quiet walk with no matches keeps failing
    /// with exit code 1, so the flag is not simply hard-wired to "found".
    #[test]
    fn finished_quiet_walk_without_matches_reports_no_results_0a954ae2() {
        let state = state_with_quiet(true);
        let mut receiver = finished_receiver(&state, 0);

        let outcome = receiver.stop().unwrap_err();

        assert_eq!(
            outcome,
            ExitCode::HasResults(false),
            "a quiet walk without matches must report that no results were found"
        );
        assert_eq!(
            i32::from(outcome),
            1,
            "fd --quiet must exit with 1 when nothing matched"
        );
    }

    /// Without `--quiet`, a finished walk always succeeds regardless of how many
    /// entries it printed.
    #[test]
    fn finished_walk_with_results_but_without_quiet_succeeds_0a954ae2() {
        let state = state_with_quiet(false);
        let mut receiver = finished_receiver(&state, 3);

        let outcome = receiver.stop().unwrap_err();

        assert_eq!(outcome, ExitCode::Success);
        assert_eq!(i32::from(outcome), 0);
    }
}

/// How the results of a `--exec` walk are handed to the receiver threads.
///
/// With `--exec` and more than one thread, several job threads execute commands in
/// parallel and share the work, which only works when every result reaches them on
/// its own. With a single thread (or with `--exec-batch`) there is nothing to share,
/// so results are handed over in larger batches instead.
#[cfg(test)]
mod exec_batch_distribution_45625e2d {
    use std::path::Path;

    use clap::Parser;
    use crossbeam_channel::bounded;

    use super::{Batch, WorkerResult, WorkerState};
    use crate::cli::Opts;
    use crate::patterns::{PatternType, build_patterns};

    const FILE_NAMES: [&str; 6] = ["a", "b", "c", "d", "e", "f"];

    /// Create a directory holding a handful of empty files to search.
    fn search_tree_45625e2d() -> tempfile::TempDir {
        let temp = tempfile::tempdir().expect("failed to create temporary directory");
        for name in FILE_NAMES {
            std::fs::write(temp.path().join(name), b"").expect("failed to create test file");
        }
        temp
    }

    /// The names of the files we expect the walk to report, sorted.
    fn expected_file_names_45625e2d() -> Vec<String> {
        let mut names: Vec<String> = FILE_NAMES.iter().map(|name| name.to_string()).collect();
        names.sort();
        names
    }

    /// Prepare the sender side of the walk exactly as `fd <cli_args>` would.
    fn worker_state_45625e2d(cli_args: &[&str]) -> WorkerState {
        let mut argv = vec![String::from("fd"), String::from(".")];
        argv.extend(cli_args.iter().map(|arg| arg.to_string()));

        let opts = Opts::try_parse_from(argv).expect("failed to parse test command line");
        let config = crate::construct_config(opts).expect("failed to build configuration");
        let patterns = build_patterns(vec![String::from(".")], PatternType::Regex, false)
            .expect("failed to build search patterns");

        WorkerState::new(patterns, config)
    }

    /// Walk `dir` and collect the batches of results that were delivered.
    fn delivered_batches_45625e2d(state: &WorkerState, dir: &Path) -> Vec<Batch> {
        let walker = state
            .build_walker(&[dir.to_path_buf()])
            .expect("failed to build walker");

        // The channel only needs to hold the messages this test looks at; the
        // collector below is quick enough (and the tree small enough) that the
        // senders never block on it.
        let (tx, rx) = bounded(64);
        state.spawn_senders(walker, tx);

        // `spawn_senders` returns once the walk is over and every sender is
        // dropped, so all delivered batches are already in the channel.
        rx.try_iter().collect()
    }

    /// The file names of the results carried by a single batch.
    fn batch_file_names_45625e2d(batch: &Batch) -> Vec<String> {
        batch
            .clone()
            .into_iter()
            .map(|result| match result {
                WorkerResult::Entry(entry) => entry
                    .path()
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned())
                    .expect("result without a file name"),
                WorkerResult::Error(err) => panic!("unexpected filesystem error: {err}"),
            })
            .collect()
    }

    /// Split the delivered batches into the results they carry.
    fn results_per_batch_45625e2d(batches: &[Batch]) -> Vec<Vec<String>> {
        batches.iter().map(batch_file_names_45625e2d).collect()
    }

    /// `fd -j4 -x echo` must hand every result to the receiver pool on its own, so
    /// that all four `--exec` job threads can share the work instead of a single
    /// thread grabbing the whole search in one batch.
    #[test]
    fn exec_results_are_delivered_one_per_batch_45625e2d() {
        let tree = search_tree_45625e2d();
        let state = worker_state_45625e2d(&["-j", "4", "-x", "echo"]);

        let batches = delivered_batches_45625e2d(&state, tree.path());
        let per_batch = results_per_batch_45625e2d(&batches);

        // Every file is found, exactly once.
        let mut found: Vec<String> = per_batch.iter().flatten().cloned().collect();
        found.sort();
        assert_eq!(found, expected_file_names_45625e2d());

        // ... and each result is delivered as a batch of its own, which is what
        // lets the four job threads pick up work in parallel.
        let sizes: Vec<usize> = per_batch.iter().map(Vec::len).collect();
        assert_eq!(
            sizes,
            vec![1usize; FILE_NAMES.len()],
            "with --exec and more than one thread, every result must be delivered on its own \
             so that the job threads can share the work"
        );
    }

    /// With a single thread there are no other job threads to share the work with,
    /// so the walk hands results over in batches. This boundary must keep working.
    #[test]
    fn exec_with_one_thread_delivers_results_in_batches_45625e2d() {
        let tree = search_tree_45625e2d();
        let state = worker_state_45625e2d(&["-j", "1", "-x", "echo"]);

        let batches = delivered_batches_45625e2d(&state, tree.path());
        let per_batch = results_per_batch_45625e2d(&batches);

        let mut found: Vec<String> = per_batch.iter().flatten().cloned().collect();
        found.sort();
        assert_eq!(found, expected_file_names_45625e2d());

        assert_eq!(
            per_batch.len(),
            1,
            "a single-threaded --exec walk delivers all results in one batch"
        );
        assert_eq!(per_batch[0].len(), FILE_NAMES.len());
    }

    /// `--exec-batch` runs a single command over all results, so its results stay
    /// batched even when several threads are configured.
    #[test]
    fn exec_batch_mode_delivers_results_in_batches_45625e2d() {
        let tree = search_tree_45625e2d();
        let state = worker_state_45625e2d(&["-j", "4", "-X", "echo"]);

        let batches = delivered_batches_45625e2d(&state, tree.path());
        let per_batch = results_per_batch_45625e2d(&batches);

        let mut found: Vec<String> = per_batch.iter().flatten().cloned().collect();
        found.sort();
        assert_eq!(found, expected_file_names_45625e2d());

        assert!(
            per_batch.len() < FILE_NAMES.len(),
            "an --exec-batch walk hands results over in batches, not one at a time"
        );
    }
}

#[cfg(test)]
mod exec_dispatch_f7c51214 {
    use std::path::PathBuf;
    use std::sync::Arc;
    use std::thread;

    use crossbeam_channel::bounded;
    use tempfile::TempDir;

    use super::{WorkerResult, WorkerState};
    use crate::config::Config;
    use crate::exec::CommandSet;
    use crate::patterns::{PatternType, build_patterns};

    /// More results than exec workers, so an uneven split between them shows up.
    const FIXTURE_FILES: usize = 100;
    /// Walker threads, which is also the number of exec workers `-j` creates.
    const THREADS: usize = 4;

    /// The configuration that `fd -x <cmd> --threads 4` (or `-X <cmd>`) produces,
    /// reduced to the fields that matter for handing results to the exec workers.
    fn exec_config(threads: usize, command: Option<Arc<CommandSet>>) -> Config {
        Config {
            full_path_base: None,
            ignore_hidden: true,
            read_fdignore: false,
            read_parent_ignore: false,
            read_vcsignore: false,
            require_git_to_read_vcsignore: false,
            read_global_ignore: false,
            follow_links: false,
            one_file_system: false,
            null_separator: false,
            max_depth: None,
            min_depth: None,
            prune: false,
            threads,
            quiet: false,
            max_buffer_time: None,
            ls_colors: None,
            interactive_terminal: false,
            file_types: None,
            extensions: None,
            format: None,
            command,
            batch_size: 0,
            exclude_patterns: Vec::new(),
            ignore_files: Vec::new(),
            size_constraints: Vec::new(),
            time_constraints: Vec::new(),
            #[cfg(unix)]
            owner_constraint: None,
            show_filesystem_errors: false,
            path_separator: None,
            actual_path_separator: std::path::MAIN_SEPARATOR.to_string(),
            max_results: None,
            strip_cwd_prefix: false,
            hyperlink: false,
            ignore_contain: Vec::new(),
        }
    }

    /// Walk `root` with the given configuration and report which paths the exec
    /// workers receive, plus how many results each hand-over carried.
    ///
    /// The batches are collected without being drained straight away, which models
    /// a worker that is still busy with the result it was given and has not gotten
    /// around to the rest of its batch yet.
    fn dispatch(config: Config, root: &PathBuf) -> (Vec<PathBuf>, Vec<usize>) {
        let patterns = build_patterns(Vec::new(), PatternType::Regex, true).unwrap();
        let state = WorkerState::new(patterns, config);
        let walker = state.build_walker(std::slice::from_ref(root)).unwrap();
        let (tx, rx) = bounded(2 * THREADS);

        let worker = thread::spawn(move || {
            let mut batches = Vec::new();
            while let Ok(batch) = rx.recv() {
                batches.push(batch);
            }
            batches
        });

        // Walks the fixture and hands the results to the worker; returns when the
        // walk is finished, i.e. the walk must terminate for the test to get here.
        state.spawn_senders(walker, tx);

        let mut paths = Vec::new();
        let mut batch_sizes = Vec::new();
        for batch in worker.join().unwrap() {
            let items: Vec<WorkerResult> = batch.into_iter().collect();
            batch_sizes.push(items.len());
            for item in items {
                match item {
                    WorkerResult::Entry(entry) => paths.push(entry.path().to_path_buf()),
                    WorkerResult::Error(err) => panic!("unexpected traversal error: {err}"),
                }
            }
        }
        paths.sort();
        (paths, batch_sizes)
    }

    /// `fd -x <cmd> --threads 4` runs the command for each result on a pool of four
    /// workers, so every result has to be handed over on its own: a worker must be
    /// able to pick up the next result as soon as it is done with the previous one.
    /// Collecting results into chunks instead leaves one worker stuck running a whole
    /// chunk while the other workers sit idle, which breaks the parallelism that
    /// `--threads` promises. Every result still has to be executed exactly once.
    #[test]
    fn exec_hands_each_result_over_separately_f7c51214() {
        let temp_dir = TempDir::new().unwrap();
        let root = temp_dir.path().to_path_buf();
        let mut expected = Vec::new();
        for i in 0..FIXTURE_FILES {
            let path = root.join(format!("result_{i:03}.txt"));
            std::fs::write(&path, b"").unwrap();
            expected.push(path);
        }
        expected.sort();

        // `fd -x echo {} -j 4`: one command run per result, spread over the workers.
        let exec = CommandSet::new([vec!["echo", "{}"]]).unwrap();
        let (paths, batch_sizes) = dispatch(exec_config(THREADS, Some(Arc::new(exec))), &root);

        assert_eq!(
            paths, expected,
            "every result must be executed exactly once, in no particular order"
        );

        let grouped: Vec<usize> = batch_sizes.iter().copied().filter(|&n| n > 1).collect();
        assert!(
            grouped.is_empty(),
            "with -x and --threads 4 each result must be handed to an idle worker on its \
             own, but {} hand-overs carried more than one result (sizes {:?})",
            grouped.len(),
            grouped
        );

        // Control: `-X/--exec-batch` deliberately runs the command once with all
        // results as arguments, so here results *are* collected into chunks. This
        // shows the walk above really does combine results when it should.
        let exec_batch = CommandSet::new_batch([vec!["echo", "{}"]]).unwrap();
        let (paths, batch_sizes) =
            dispatch(exec_config(THREADS, Some(Arc::new(exec_batch))), &root);

        assert_eq!(
            paths, expected,
            "every result must reach the batched command exactly once"
        );
        assert!(
            batch_sizes.iter().any(|&n| n > 1),
            "with -X the results are meant to be collected into batches, but every \
             hand-over carried at most one result (sizes {:?})",
            batch_sizes
        );
    }
}

#[cfg(test)]
mod spawn_senders_batching_051c4d7c {
    use super::{Batch, WorkerResult, WorkerState};
    use crate::cli::Opts;
    use crate::config::Config;
    use crate::patterns::{PatternType, build_patterns};
    use clap::Parser;
    use std::fs::File;
    use std::path::PathBuf;

    fn config_for_exec(threads: usize, batch: bool) -> Config {
        let threads_arg = format!("--threads={threads}");
        let exec_arg = if batch { "--exec-batch" } else { "--exec" };
        let opts = Opts::parse_from([
            "fd",
            threads_arg.as_str(),
            "--no-ignore-parent",
            "--no-global-ignore-file",
            exec_arg,
            "echo",
        ]);
        crate::construct_config(opts).expect("valid config")
    }

    fn collect_batches(threads: usize, batch_mode: bool, file_count: usize) -> Vec<Vec<PathBuf>> {
        let temp = tempfile::tempdir().expect("temp dir");
        for i in 0..file_count {
            File::create(temp.path().join(format!("f{i:03}.txt"))).expect("fixture file");
        }

        let patterns = build_patterns(Vec::new(), PatternType::Regex, true).expect("patterns");
        let state = WorkerState::new(patterns, config_for_exec(threads, batch_mode));
        let paths = vec![temp.path().to_path_buf()];
        let walker = state.build_walker(&paths).expect("walker");

        // Unbounded so the sender never blocks even though the receiver only
        // drains after the walk has completely finished. This keeps the
        // grouping of entries into batches deterministic.
        let (tx, rx) = crossbeam_channel::unbounded();
        state.spawn_senders(walker, tx);

        rx.into_iter()
            .map(|batch: Batch| {
                batch
                    .into_iter()
                    .map(|result| match result {
                        WorkerResult::Entry(entry) => entry.path().to_path_buf(),
                        WorkerResult::Error(err) => panic!("unexpected walk error: {err}"),
                    })
                    .collect()
            })
            .collect()
    }

    #[test]
    fn single_exec_worker_batches_entries_051c4d7c() {
        let file_count = 300;
        let batches = collect_batches(1, false, file_count);
        let lengths: Vec<usize> = batches.iter().map(Vec::len).collect();
        let total: usize = lengths.iter().sum();

        assert_eq!(total, file_count, "batch lengths: {lengths:?}");
        assert!(
            lengths.iter().all(|&len| len <= 256),
            "batches must respect the 256-entry cap: {lengths:?}"
        );
        assert!(
            lengths.iter().any(|&len| len > 1),
            "a single --exec worker should receive entries in batches, not one per message: {lengths:?}"
        );

        let mut paths: Vec<_> = batches.into_iter().flatten().collect();
        paths.sort();
        let base = paths[0].parent().unwrap().to_path_buf();
        let mut expected: Vec<PathBuf> = (0..file_count)
            .map(|i| base.join(format!("f{i:03}.txt")))
            .collect();
        expected.sort();
        assert_eq!(paths, expected);
    }

    #[test]
    fn multi_exec_workers_send_one_entry_per_batch_051c4d7c() {
        let file_count = 60;
        let batches = collect_batches(4, false, file_count);
        let lengths: Vec<usize> = batches.iter().map(Vec::len).collect();

        assert_eq!(lengths.iter().sum::<usize>(), file_count);
        assert!(
            lengths.iter().all(|&len| len == 1),
            "with multiple --exec receivers each entry must be sent on its own for even distribution: {lengths:?}"
        );
    }
}
