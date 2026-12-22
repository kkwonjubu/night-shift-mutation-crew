use std::num::NonZeroUsize;
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::anyhow;
use clap::{
    Arg, ArgAction, ArgGroup, ArgMatches, Command, Parser, ValueEnum, builder::ArgPredicate,
    error::ErrorKind, value_parser,
};
#[cfg(feature = "completions")]
use clap_complete::Shell;
use normpath::PathExt;

use crate::exec::CommandSet;
use crate::filesystem;
#[cfg(unix)]
use crate::filter::OwnerFilter;
use crate::filter::SizeFilter;

/// A program to find entries in your filesystem with regex and glob based matching.
///
/// By default, fd respects gitignore rules, ignores hidden directories, and uses smart case (only
/// case sensitive if the pattern contains an uppercase character).
///
/// You can use '' or . as the search pattern to match all files.
///
/// Options may be given anywhere on the command line.
#[derive(Parser)]
#[command(
    name = "fd",
    version,
    about = "A program to find entries in your filesystem with regex and glob based matching. By default, fd respects gitignore rules, ignores hidden directories, and uses smart case.",
    after_long_help = "Bugs can be reported on GitHub: https://github.com/sharkdp/fd/issues",
    max_term_width = 98,
    args_override_self = true,
    group(ArgGroup::new("execs").args(&["exec", "exec_batch", "list_details"]).conflicts_with_all(&[
            "max_results", "quiet", "max_one_result"])),
)]
pub struct Opts {
    /// Include hidden directories and files in the search results (default:
    /// hidden files and directories are skipped). Files and directories are
    /// considered to be hidden if their name starts with a `.` sign (dot).
    /// Any files or directories that are ignored due to the rules described by
    /// --no-ignore are still ignored unless otherwise specified.
    /// The flag can be overridden with --no-hidden.
    #[arg(
        long,
        short = 'H',
        help = "Search hidden files and directories",
        long_help,
        default_value_ifs([
            ("no_hidden", ArgPredicate::IsPresent, Some("false")),
            ("rg_alias_hidden_ignore", ArgPredicate::IsPresent, Some("true")),
        ])
    )]
    pub hidden: bool,

    /// Overrides --hidden
    #[arg(long, overrides_with = "hidden", hide = true, action = ArgAction::SetTrue)]
    no_hidden: (),

    /// Show search results from files and directories that would otherwise be
    /// ignored by '.gitignore', '.ignore', '.fdignore', or the global ignore file.
    /// The flag can be overridden with --ignore.
    #[arg(
        long,
        short = 'I',
        help = "Do not respect .(git|fd)ignore files",
        long_help,
        default_value_ifs([
            ("ignore", ArgPredicate::IsPresent, Some("false")),
            ("rg_alias_hidden_ignore", ArgPredicate::IsPresent, Some("true")),
        ])
    )]
    pub no_ignore: bool,

    /// Overrides --no-ignore
    #[arg(long, overrides_with = "no_ignore", hide = true, action = ArgAction::SetTrue)]
    ignore: (),

    ///Show search results from files and directories that
    ///would otherwise be ignored by '.gitignore' files.
    ///The flag can be overridden with --ignore-vcs.
    #[arg(
        long,
        hide_short_help = true,
        help = "Do not respect .gitignore files",
        long_help
    )]
    pub no_ignore_vcs: bool,

    /// Overrides --no-ignore-vcs
    #[arg(long, overrides_with = "no_ignore_vcs", hide = true, action = ArgAction::SetTrue)]
    ignore_vcs: (),

    /// Do not require a git repository to respect gitignores.
    /// By default, fd will only respect global gitignore rules, .gitignore rules,
    /// and local exclude rules if fd detects that you are searching inside a
    /// git repository. This flag allows you to relax this restriction such that
    /// fd will respect all git related ignore rules regardless of whether you're
    /// searching in a git repository or not.
    ///
    ///
    /// This flag can be disabled with --require-git.
    #[arg(
        long,
        overrides_with = "require_git",
        hide_short_help = true,
        // same description as ripgrep's flag: ripgrep/crates/core/app.rs
        long_help
    )]
    pub no_require_git: bool,

    /// Overrides --no-require-git
    #[arg(long, overrides_with = "no_require_git", hide = true, action = ArgAction::SetTrue)]
    require_git: (),

    /// Show search results from files and directories that would otherwise be
    /// ignored by '.gitignore', '.ignore', or '.fdignore' files in parent directories.
    /// The flag can be overridden with --ignore-parent.
    #[arg(
        long,
        hide_short_help = true,
        help = "Do not respect .(git|fd)ignore files in parent directories",
        long_help
    )]
    pub no_ignore_parent: bool,

    /// Overrides --no-ignore-parent
    #[arg(long, overrides_with = "no_ignore_parent", hide = true, action = ArgAction::SetTrue)]
    ignore_parent: (),

    /// Do not respect the global ignore file
    #[arg(long, hide = true)]
    pub no_global_ignore_file: bool,

    /// Perform an unrestricted search, including ignored and hidden files. This is
    /// an alias for '--no-ignore --hidden'.
    #[arg(
        long = "unrestricted",
        short = 'u',
        hide_short_help = true,
        help = "Unrestricted search, alias for '--no-ignore --hidden'",
        long_help
    )]
    rg_alias_hidden_ignore: bool,

    /// Case-sensitive search (default: smart case)
    #[arg(
        long,
        short = 's',
        overrides_with("ignore_case"),
        long_help = "Perform a case-sensitive search. By default, fd uses case-insensitive \
                     searches, unless the pattern contains an uppercase character (smart \
                     case)."
    )]
    pub case_sensitive: bool,

    /// Perform a case-insensitive search. By default, fd uses case-insensitive
    /// searches, unless the pattern contains an uppercase character (smart
    /// case).
    #[arg(
        long,
        short = 'i',
        overrides_with("case_sensitive"),
        help = "Case-insensitive search (default: smart case)",
        long_help
    )]
    pub ignore_case: bool,

    /// Perform a glob-based search instead of a regular expression search.
    #[arg(
        long,
        short = 'g',
        conflicts_with("fixed_strings"),
        help = "Glob-based search (default: regular expression)",
        long_help
    )]
    pub glob: bool,

    /// Perform a regular-expression based search (default). This can be used to
    /// override --glob.
    #[arg(
        long,
        overrides_with("glob"),
        hide_short_help = true,
        help = "Regular-expression based search (default)",
        long_help
    )]
    pub regex: bool,

    /// Treat the pattern as a literal string instead of a regular expression. Note
    /// that this also performs substring comparison. If you want to match on an
    /// exact filename, consider using '--glob' or '--exact' instead.
    #[arg(
        long,
        short = 'F',
        alias = "literal",
        hide_short_help = true,
        help = "Treat pattern as literal string instead of regex",
        long_help
    )]
    pub fixed_strings: bool,

    /// Perform an exact match. This is equivalent to '--fixed-strings' but requires
    /// the pattern to match the entire filename (or path if '--full-path' is used),
    /// rather than a substring. Special regex characters in the pattern are treated
    /// as literal characters.
    #[arg(
        long,
        conflicts_with_all(["glob", "fixed_strings"]),
        hide_short_help = true,
        help = "Match the entire filename exactly (literal, non-substring)",
        long_help
    )]
    pub exact: bool,

    /// Add additional required search patterns, all of which must be matched. Multiple
    /// additional patterns can be specified. The patterns are regular
    /// expressions, unless '--glob' or '--fixed-strings' is used.
    #[arg(
        long = "and",
        value_name = "pattern",
        help = "Additional search patterns that need to be matched",
        long_help,
        hide_short_help = true,
        allow_hyphen_values = true
    )]
    pub exprs: Option<Vec<String>>,

    /// Shows the full path starting from the root as opposed to relative paths.
    /// The flag can be overridden with --relative-path.
    #[arg(
        long,
        short = 'a',
        help = "Show absolute instead of relative paths",
        long_help
    )]
    pub absolute_path: bool,

    /// Overrides --absolute-path
    #[arg(long, overrides_with = "absolute_path", hide = true, action = ArgAction::SetTrue)]
    relative_path: (),

    /// Use a detailed listing format like 'ls -l'. This is basically an alias
    /// for '--exec-batch ls -l' with some additional 'ls' options. This can be
    /// used to see more metadata, to show symlink targets and to achieve a
    /// deterministic sort order.
    #[arg(
        long,
        short = 'l',
        conflicts_with("absolute_path"),
        help = "Use a long listing format with file metadata",
        long_help
    )]
    pub list_details: bool,

    /// Follow symbolic links
    #[arg(
        long,
        short = 'L',
        alias = "dereference",
        long_help = "By default, fd does not descend into symlinked directories. Using this \
                     flag, symbolic links are also traversed. \
                     Flag can be overridden with --no-follow."
    )]
    pub follow: bool,

    /// Overrides --follow
    #[arg(long, overrides_with = "follow", hide = true, action = ArgAction::SetTrue)]
    no_follow: (),

    /// By default, the search pattern is only matched against the filename (or directory name). Using this flag, the pattern is matched against the full (absolute) path. Example:
    ///   fd --glob -p '**/.git/config'
    #[arg(
        long,
        short = 'p',
        help = "Search full abs. path (default: filename only)",
        long_help,
        verbatim_doc_comment
    )]
    pub full_path: bool,

    /// Separate search results by the null character (instead of newlines).
    /// Useful for piping results to 'xargs'.
    #[arg(
        long = "print0",
        short = '0',
        conflicts_with("list_details"),
        hide_short_help = true,
        help = "Separate search results by the null character",
        long_help
    )]
    pub null_separator: bool,

    /// Limit the directory traversal to a given depth. By default, there is no
    /// limit on the search depth.
    #[arg(
        long,
        short = 'd',
        value_name = "depth",
        alias("maxdepth"),
        help = "Set maximum search depth (default: none)",
        long_help
    )]
    max_depth: Option<usize>,

    /// Only show search results starting at the given depth.
    /// See also: '--max-depth' and '--exact-depth'
    #[arg(
        long,
        value_name = "depth",
        hide_short_help = true,
        alias("mindepth"),
        help = "Only show search results starting at the given depth.",
        long_help
    )]
    min_depth: Option<usize>,

    /// Only show search results at the exact given depth. This is an alias for
    /// '--min-depth <depth> --max-depth <depth>'.
    #[arg(long, value_name = "depth", hide_short_help = true, conflicts_with_all(&["max_depth", "min_depth"]),
    help = "Only show search results at the exact given depth",
        long_help,
        )]
    exact_depth: Option<usize>,

    /// Exclude files/directories that match the given glob pattern. This
    /// overrides any other ignore logic. Multiple exclude patterns can be
    /// specified.
    ///
    /// Examples:
    /// {n}  --exclude '*.pyc'
    /// {n}  --exclude node_modules
    #[arg(
        long,
        short = 'E',
        value_name = "glob",
        help = "Exclude entries that match the given glob pattern",
        long_help
    )]
    pub exclude: Vec<String>,

    /// Do not traverse into directories that match the search criteria. If
    /// you want to exclude specific directories, use the '--exclude=…' option.
    #[arg(long, hide_short_help = true, conflicts_with_all(&["size", "exact_depth"]),
        long_help,
        )]
    pub prune: bool,

    /// Filter the search by type:
    /// {n}  'f' or 'file':         regular files
    /// {n}  'd' or 'dir' or 'directory':    directories
    /// {n}  'l' or 'symlink':      symbolic links
    /// {n}  's' or 'socket':       socket
    /// {n}  'p' or 'pipe':         named pipe (FIFO)
    /// {n}  'b' or 'block-device': block device
    /// {n}  'c' or 'char-device':  character device
    /// {n}{n}  'x' or 'executable':   executables
    /// {n}  'e' or 'empty':        empty files or directories
    ///
    /// This option can be specified more than once to include multiple file types.
    /// Searching for '--type file --type symlink' will show both regular files as
    /// well as symlinks. Note that the 'executable' and 'empty' filters work differently:
    /// '--type executable' implies '--type file' by default. And '--type empty' searches
    /// for empty files and directories, unless either '--type file' or '--type directory'
    /// is specified in addition.
    ///
    /// Examples:
    /// {n}  - Only search for files:
    /// {n}      fd --type file …
    /// {n}      fd -tf …
    /// {n}  - Find both files and symlinks
    /// {n}      fd --type file --type symlink …
    /// {n}      fd -tf -tl …
    /// {n}  - Find executable files:
    /// {n}      fd --type executable
    /// {n}      fd -tx
    /// {n}  - Find empty files:
    /// {n}      fd --type empty --type file
    /// {n}      fd -te -tf
    /// {n}  - Find empty directories:
    /// {n}      fd --type empty --type directory
    /// {n}      fd -te -td
    #[arg(
        long = "type",
        short = 't',
        value_name = "filetype",
        hide_possible_values = true,
        value_enum,
        help = "Filter by type: file (f), directory (d/dir), symlink (l), \
                executable (x), empty (e), socket (s), pipe (p), \
                char-device (c), block-device (b)",
        long_help
    )]
    pub filetype: Option<Vec<FileType>>,

    /// Filter results by extension. By default, this matches all entry types
    /// (including directories whose names end with the extension). Use `--type`
    /// to restrict the search to specific types. Multiple extensions can be specified.
    ///
    /// If you want to search for files without extension,
    /// you can use the regex '^[^.]+$' as a normal search pattern.
    #[arg(
        long = "extension",
        short = 'e',
        value_name = "ext",
        help = "Filter by extension",
        long_help
    )]
    pub extensions: Option<Vec<String>>,

    /// Limit results based on the size of files using the format <+-><NUM><UNIT>.
    ///    '+': file size must be greater than or equal to this
    ///    '-': file size must be less than or equal to this
    ///
    /// If neither '+' nor '-' is specified, file size must be exactly equal to this.
    ///    'NUM':  The numeric size (e.g. 500)
    ///    'UNIT': The units for NUM. They are not case-sensitive.
    /// Allowed unit values:
    ///     'b':  bytes
    ///     'k':  kilobytes (base ten, 10^3 = 1000 bytes)
    ///     'm':  megabytes
    ///     'g':  gigabytes
    ///     't':  terabytes
    ///     'ki': kibibytes (base two, 2^10 = 1024 bytes)
    ///     'mi': mebibytes
    ///     'gi': gibibytes
    ///     'ti': tebibytes
    #[arg(long, short = 'S', value_parser = SizeFilter::from_string, allow_hyphen_values = true, verbatim_doc_comment, value_name = "size",
        help = "Limit results based on the size of files",
        long_help,
        verbatim_doc_comment,
        )]
    pub size: Vec<SizeFilter>,

    /// Filter results based on the file modification time. Files with modification times
    /// greater than the argument are returned. The argument can be provided
    /// as a specific point in time (YYYY-MM-DD HH:MM:SS or @timestamp) or as a duration (10h, 1d, 35min, PT10H).
    /// If the time is not specified, it defaults to 00:00:00.
    /// '--change-newer-than', '--newer', or '--changed-after' can be used as aliases.
    ///
    /// Examples:
    /// {n}    --changed-within 2weeks
    /// {n}    --change-newer-than '2018-10-27 10:00:00'
    /// {n}    --newer 2018-10-27
    /// {n}    --changed-after 1day
    /// {n}    --changed-within P5D
    #[arg(
        long,
        alias("change-newer-than"),
        alias("newer"),
        alias("changed-after"),
        value_name = "date|dur",
        help = "Filter by file modification time (newer than)",
        long_help
    )]
    pub changed_within: Option<String>,

    /// Filter results based on the file modification time. Files with modification times
    /// less than the argument are returned. The argument can be provided
    /// as a specific point in time (YYYY-MM-DD HH:MM:SS or @timestamp) or as a duration (10h, 1d, 35min, PT10H).
    /// '--change-older-than' or '--older' can be used as aliases.
    ///
    /// Examples:
    /// {n}    --changed-before '2018-10-27 10:00:00'
    /// {n}    --change-older-than 2weeks
    /// {n}    --older 2018-10-27
    /// {n}    --change-older-than P5D
    #[arg(
        long,
        alias("change-older-than"),
        alias("older"),
        value_name = "date|dur",
        help = "Filter by file modification time (older than)",
        long_help
    )]
    pub changed_before: Option<String>,

    /// Filter files by their user and/or group.
    /// Format: [(user|uid)][:(group|gid)]. Either side is optional.
    /// Precede either side with a '!' to exclude files instead.
    ///
    /// Examples:
    /// {n}    --owner john
    /// {n}    --owner :students
    /// {n}    --owner '!john:students'
    #[cfg(unix)]
    #[arg(long, short = 'o', value_parser = OwnerFilter::from_string, value_name = "user:group",
        help = "Filter by owning user and/or group",
        long_help,
        )]
    pub owner: Option<OwnerFilter>,

    /// Instead of printing the file normally, print the format string with the following placeholders replaced:
    ///   '{}': path (of the current search result)
    ///   '{/}': basename
    ///   '{//}': parent directory
    ///   '{.}': path without file extension
    ///   '{/.}': basename without file extension
    #[arg(
        long,
        value_name = "fmt",
        help = "Print results according to template",
        conflicts_with = "list_details",
        allow_hyphen_values = true
    )]
    pub format: Option<String>,

    #[command(flatten)]
    pub exec: Exec,

    /// Maximum number of arguments to pass to the command given with -X.
    /// If the number of results is greater than the given size,
    /// the command given with -X is run again with remaining arguments.
    /// A batch size of zero means there is no limit (default), but note
    /// that batching might still happen due to OS restrictions on the
    /// maximum length of command lines.
    #[arg(
        long,
        value_name = "size",
        hide_short_help = true,
        requires("exec_batch"),
        value_parser = value_parser!(usize),
        default_value_t,
        help = "Max number of arguments to run as a batch size with -X",
        long_help,
    )]
    pub batch_size: usize,

    /// Add a custom ignore-file in '.gitignore' format. These files have a low precedence.
    #[arg(
        long,
        value_name = "path",
        hide_short_help = true,
        help = "Add a custom ignore-file in '.gitignore' format",
        long_help
    )]
    pub ignore_file: Vec<PathBuf>,

    /// Declare when to use color for the pattern match output
    #[arg(
        long,
        short = 'c',
        value_enum,
        default_value_t = ColorWhen::Auto,
        value_name = "when",
        help = "When to use colors",
        long_help,
    )]
    pub color: ColorWhen,

    /// Add a terminal hyperlink to a file:// url for each path in the output.
    ///
    /// Auto mode  is used if no argument is given to this option.
    ///
    /// This doesn't do anything for --exec and --exec-batch.
    #[arg(
        long,
        alias = "hyper",
        value_name = "when",
        require_equals = true,
        value_enum,
        default_value_t = HyperlinkWhen::Never,
        default_missing_value = "auto",
        num_args = 0..=1,
        help = "Add hyperlinks to output paths"
    )]
    pub hyperlink: HyperlinkWhen,

    /// Ignore directories containing the named entry.
    #[arg(long, value_name = "name")]
    pub ignore_contain: Vec<String>,

    /// Set number of threads to use for searching & executing (default: number
    /// of available CPU cores, up to a maximum of 64). Values above 1024 are
    /// rejected.
    #[arg(long, short = 'j', value_name = "num", hide_short_help = true, value_parser = parse_threads)]
    pub threads: Option<NonZeroUsize>,

    /// Milliseconds to buffer before streaming search results to console
    ///
    /// Amount of time in milliseconds to buffer, before streaming the search
    /// results to the console.
    #[arg(long, hide = true, value_parser = parse_millis)]
    pub max_buffer_time: Option<Duration>,

    ///Limit the number of search results to 'count' and quit immediately.
    #[arg(
        long,
        value_name = "count",
        hide_short_help = true,
        overrides_with("max_one_result"),
        help = "Limit the number of search results",
        long_help
    )]
    max_results: Option<usize>,

    /// Limit the search to a single result and quit immediately.
    /// This is an alias for '--max-results=1'.
    #[arg(
        short = '1',
        hide_short_help = true,
        overrides_with("max_results"),
        help = "Limit search to a single result",
        long_help
    )]
    max_one_result: bool,

    /// When the flag is present, the program does not print anything and will
    /// return with an exit code of 0 if there is at least one match. Otherwise, the
    /// exit code will be 1.
    /// '--has-results' can be used as an alias.
    #[arg(
        long,
        short = 'q',
        alias = "has-results",
        hide_short_help = true,
        conflicts_with("max_results"),
        help = "Print nothing, exit code 0 if match found, 1 otherwise",
        long_help
    )]
    pub quiet: bool,

    /// Enable the display of filesystem errors for situations such as
    /// insufficient permissions or dead symlinks.
    #[arg(
        long,
        hide_short_help = true,
        help = "Show filesystem errors",
        long_help
    )]
    pub show_errors: bool,

    /// Change the current working directory of fd to the provided path. This
    /// means that search results will be shown with respect to the given base
    /// path. Note that relative paths which are passed to fd via the positional
    /// <path> argument or the '--search-path' option will also be resolved
    /// relative to this directory.
    #[arg(
        long,
        short = 'C',
        value_name = "path",
        hide_short_help = true,
        help = "Change current working directory",
        long_help
    )]
    pub base_directory: Option<PathBuf>,

    /// the search pattern which is either a regular expression (default) or a glob
    /// pattern (if --glob is used). If no pattern has been specified, every entry
    /// is considered a match. If your pattern starts with a dash (-), make sure to
    /// pass '--' first, or it will be considered as a flag (fd -- '-foo').
    #[arg(
        value_name = "pattern",
        help = "the search pattern (a regular expression, unless '--glob' is used; optional)",
        long_help
    )]
    pub pattern: Option<String>,

    /// Set the path separator to use when printing file paths. The default is
    /// the OS-specific separator ('/' on Unix, '\' on Windows).
    #[arg(
        long,
        value_name = "separator",
        hide_short_help = true,
        help = "Set path separator when printing file paths",
        long_help
    )]
    pub path_separator: Option<String>,

    /// The directory where the filesystem search is rooted (optional). If
    /// omitted, search the current working directory.
    /// If supplied, the pattern must come first.
    #[arg(action = ArgAction::Append,
        value_name = "path",
        help = "the root directories for the filesystem search (optional, requires pattern first)",
        long_help,
        )]
    path: Vec<PathBuf>,

    /// Provide paths to search as an alternative to the positional <path>
    /// argument. Changes the usage to `fd [OPTIONS] --search-path <path>
    /// --search-path <path2> [<pattern>]`
    #[arg(
        long,
        conflicts_with("path"),
        value_name = "search-path",
        hide_short_help = true,
        help = "Provides paths to search as an alternative to the positional <path> argument",
        long_help
    )]
    search_path: Vec<PathBuf>,

    /// By default, relative paths are prefixed with './' when -x/--exec,
    /// -X/--exec-batch, or -0/--print0 are given, to reduce the risk of a
    /// path starting with '-' being treated as a command line option. Use
    /// this flag to change this behavior. If this flag is used without a value,
    /// it is equivalent to passing "always". In "auto" mode, prefixes are only
    /// stripped without explicit search paths.
    #[arg(
        long,
        value_name = "when",
        hide_short_help = true,
        require_equals = true,
        long_help
    )]
    strip_cwd_prefix: Option<Option<StripCwdWhen>>,

    /// By default, fd will traverse the file system tree as far as other options
    /// dictate. With this flag, fd ensures that it does not descend into a
    /// different file system than the one it started in. Comparable to the -mount
    /// or -xdev filters of find(1).
    #[cfg(any(unix, windows))]
    #[arg(long, aliases(&["mount", "xdev"]), hide_short_help = true, long_help)]
    pub one_file_system: bool,

    #[cfg(feature = "completions")]
    #[arg(long, hide = true, exclusive = true)]
    gen_completions: Option<Option<Shell>>,
}

impl Opts {
    pub fn search_paths(&self) -> anyhow::Result<Vec<PathBuf>> {
        // would it make sense to concatenate these?
        let paths = if !self.path.is_empty() {
            &self.path
        } else if !self.search_path.is_empty() {
            &self.search_path
        } else {
            let current_directory = Path::new(".");
            ensure_current_directory_exists(current_directory)?;
            return Ok(vec![self.normalize_path(current_directory)]);
        };
        Ok(paths
            .iter()
            .filter_map(|path| {
                if filesystem::is_existing_directory(path) {
                    Some(self.normalize_path(path))
                } else {
                    // We use debug for the path to make it more readable if it has special characters
                    // Should we use a more reliable escape?
                    print_error!(
                        "Search path {:?} is not a directory.",
                        path.to_string_lossy().as_ref()
                    );
                    None
                }
            })
            .collect())
    }

    fn normalize_path(&self, path: &Path) -> PathBuf {
        if self.absolute_path {
            filesystem::absolute_path(path.normalize().unwrap().as_path()).unwrap()
        } else if path == Path::new("-") {
            // Prefix "-" so the underlying walker treats it as a path.
            // See sharkdp/fd#849.
            Path::new(".").join(path)
        } else {
            path.to_path_buf()
        }
    }

    pub fn no_search_paths(&self) -> bool {
        self.path.is_empty() && self.search_path.is_empty()
    }

    pub fn max_depth(&self) -> Option<usize> {
        self.max_depth.or(self.exact_depth)
    }

    pub fn min_depth(&self) -> Option<usize> {
        self.min_depth.or(self.exact_depth)
    }

    pub fn threads(&self) -> NonZeroUsize {
        self.threads.unwrap_or_else(default_num_threads)
    }

    pub fn max_results(&self) -> Option<usize> {
        self.max_results
            .filter(|&m| m > 0)
            .or_else(|| self.max_one_result.then_some(1))
    }

    pub fn strip_cwd_prefix<P: FnOnce() -> bool>(&self, auto_pred: P) -> bool {
        use self::StripCwdWhen::*;
        match self.strip_cwd_prefix.map_or(Auto, |o| o.unwrap_or(Always)) {
            Auto => self.no_search_paths() && auto_pred(),
            Always => true,
            Never => false,
        }
    }

    #[cfg(feature = "completions")]
    pub fn gen_completions(&self) -> anyhow::Result<Option<Shell>> {
        self.gen_completions
            .map(|maybe_shell| match maybe_shell {
                Some(sh) => Ok(sh),
                None => {
                    Shell::from_env().ok_or_else(|| anyhow!("Unable to get shell from environment"))
                }
            })
            .transpose()
    }
}

/// Get the default number of threads to use, if not explicitly specified.
fn default_num_threads() -> NonZeroUsize {
    // If we can't get the amount of parallelism for some reason, then
    // default to a single thread, because that is safe.
    let fallback = NonZeroUsize::MIN;
    // To limit startup overhead on massively parallel machines, don't use more
    // than 64 threads.
    let limit = NonZeroUsize::new(64).unwrap();

    std::thread::available_parallelism()
        .unwrap_or(fallback)
        .min(limit)
}

#[derive(Copy, Clone, PartialEq, Eq, ValueEnum)]
pub enum FileType {
    #[value(alias = "f")]
    File,
    #[value(alias = "d", alias = "dir")]
    Directory,
    #[value(alias = "l")]
    Symlink,
    #[value(alias = "b")]
    BlockDevice,
    #[value(alias = "c")]
    CharDevice,
    /// A file which is executable by the current effective user
    #[value(alias = "x")]
    Executable,
    #[value(alias = "e")]
    Empty,
    #[value(alias = "s")]
    Socket,
    #[value(alias = "p")]
    Pipe,
}

#[derive(Copy, Clone, PartialEq, Eq, Debug, ValueEnum)]
pub enum ColorWhen {
    /// show colors if the output goes to an interactive console (default)
    Auto,
    /// always use colorized output
    Always,
    /// do not use colorized output
    Never,
}

#[derive(Copy, Clone, PartialEq, Eq, Debug, ValueEnum)]
pub enum StripCwdWhen {
    /// Use the default behavior
    Auto,
    /// Always strip the ./ at the beginning of paths
    Always,
    /// Never strip the ./
    Never,
}

#[derive(Copy, Clone, PartialEq, Eq, Debug, ValueEnum)]
pub enum HyperlinkWhen {
    /// Use hyperlinks only if color is enabled
    Auto,
    /// Always use hyperlinks when printing file paths
    Always,
    /// Never use hyperlinks
    Never,
}

// there isn't a derive api for getting grouped values yet,
// so we have to use hand-rolled parsing for exec and exec-batch
pub struct Exec {
    pub command: Option<CommandSet>,
}

impl clap::FromArgMatches for Exec {
    fn from_arg_matches(matches: &ArgMatches) -> clap::error::Result<Self> {
        let command = matches
            .get_occurrences::<String>("exec")
            .map(CommandSet::new)
            .or_else(|| {
                matches
                    .get_occurrences::<String>("exec_batch")
                    .map(CommandSet::new_batch)
            })
            .transpose()
            .map_err(|e| clap::Error::raw(ErrorKind::InvalidValue, e))?;
        Ok(Self { command })
    }

    fn update_from_arg_matches(&mut self, matches: &ArgMatches) -> clap::error::Result<()> {
        *self = Self::from_arg_matches(matches)?;
        Ok(())
    }
}

impl clap::Args for Exec {
    fn augment_args(cmd: Command) -> Command {
        cmd.arg(Arg::new("exec")
            .action(ArgAction::Append)
            .long("exec")
            .short('x')
            .num_args(1..)
                .allow_hyphen_values(true)
                .value_terminator(";")
                .value_name("cmd")
                .conflicts_with("list_details")
                .help("Execute a command for each search result")
                .long_help(
                    "Execute a command for each search result in parallel (use --threads=1 for sequential command execution). \
                     The order in which different search results are processed and their output is printed is not guaranteed, even with --threads=1. \
                     All positional arguments following --exec are considered to be arguments to the command - not to fd. \
                     It is therefore recommended to place the '-x'/'--exec' option last. \
                     Use '\\;' to terminate the command template if you need to continue passing fd arguments afterwards.\n\n\
                     Specify this option multiple times to run several commands for each file or directory found. \
                     For each file or directory, fd runs these commands one after another in the order they appear on the command line. \
                     Terminate each command except the last with '\\;'. \
                     When running in parallel, fd buffers command output and prints it together for each search result, \
                     without interleaving it with command output for other results.\n\n\
                     The following placeholders are substituted before the command is executed:\n  \
                       '{}':   path (of the current search result)\n  \
                       '{/}':  basename\n  \
                       '{//}': parent directory\n  \
                       '{.}':  path without file extension\n  \
                       '{/.}': basename without file extension\n  \
                       '{{':   literal '{' (for escaping)\n  \
                       '}}':   literal '}' (for escaping)\n\n\
                     If no placeholder is present, an implicit \"{}\" at the end is assumed.\n\n\
                     Placeholders are passed through the shell, so shell quoting rules apply. Quote the placeholder if your shell would otherwise expand or transform it (for example, \"{}\").\n\n\
                     Examples:\n\n  \
                       - find all *.zip files and unzip them:\n\n      \
                           fd -e zip -x unzip\n\n  \
                       - find *.h and *.cpp files and run \"clang-format -i ..\" for each of them:\n\n      \
                           fd -e h -e cpp -x clang-format -i\n\n  \
                       - search within `src/` and echo each match (place `-x` last):\n\n      \
                           fd . src -x echo\n\n  \
                       - Convert all *.jpg files to *.png files:\n\n      \
                           fd -e jpg -x convert {} {.}.png\
                    ",
                ),
        )
        .arg(
            Arg::new("exec_batch")
                .action(ArgAction::Append)
                .long("exec-batch")
                .short('X')
                .num_args(1..)
                .allow_hyphen_values(true)
                .value_terminator(";")
                .value_name("cmd")
                .conflicts_with_all(["exec", "list_details"])
                .help("Execute a command with all search results at once")
                .long_help(
                    "Execute the given command once, with all search results as arguments.\n\
                     The order of the arguments is non-deterministic, and should not be relied upon.\n\
                     One of the following placeholders is substituted before the command is executed:\n  \
                       '{}':   path (of all search results)\n  \
                       '{/}':  basename\n  \
                       '{//}': parent directory\n  \
                       '{.}':  path without file extension\n  \
                       '{/.}': basename without file extension\n  \
                       '{{':   literal '{' (for escaping)\n  \
                       '}}':   literal '}' (for escaping)\n\n\
                     If no placeholder is present, an implicit \"{}\" at the end is assumed.\n\n\
                     Placeholders are passed through the shell, so shell quoting rules apply. Quote the placeholder if your shell would otherwise expand or transform it (for example, \"{}\").\n\n\
                     Examples:\n\n  \
                       - Find all test_*.py files and open them in your favorite editor:\n\n      \
                           fd -g 'test_*.py' -X vim\n\n  \
                       - Find all *.rs files and count the lines with \"wc -l ...\":\n\n      \
                           fd -e rs -X wc -l\
                     "
                ),
        )
    }

    fn augment_args_for_update(cmd: Command) -> Command {
        Self::augment_args(cmd)
    }
}

fn parse_millis(arg: &str) -> Result<Duration, std::num::ParseIntError> {
    Ok(Duration::from_millis(arg.parse()?))
}

const MAX_THREADS: usize = 1024;

/// Parse and validate the `--threads` value.
///
/// The value is used directly as the number of worker threads and, doubled, as
/// the capacity of the internal results channel, so an unbounded value makes
/// `fd` panic (`capacity overflow`, or a failed thread spawn) instead of
/// reporting a normal error, see #2078.
///
/// The maximum is deliberately loose: no current system has more than a couple
/// of hundred hardware threads, and 1024 worker threads already reserve about
/// 2 GiB of stack, so a larger value cannot be scheduled usefully anyway.
fn parse_threads(arg: &str) -> Result<NonZeroUsize, String> {
    let n: NonZeroUsize = arg
        .parse()
        .map_err(|e: std::num::ParseIntError| e.to_string())?;
    if n.get() > MAX_THREADS {
        return Err(format!("must not be greater than {MAX_THREADS}"));
    }
    Ok(n)
}

fn ensure_current_directory_exists(current_directory: &Path) -> anyhow::Result<()> {
    if filesystem::is_existing_directory(current_directory) {
        Ok(())
    } else {
        Err(anyhow!(
            "Could not retrieve current directory (has it been deleted?)."
        ))
    }
}

#[test]
fn test_parse_threads() {
    assert_eq!(
        parse_threads(&MAX_THREADS.to_string()),
        NonZeroUsize::new(1024).ok_or("".to_string())
    );
    assert!(
        parse_threads(&format!("{}", MAX_THREADS + 1)).is_err(),
        "parse_threads didn't limit threads to MAX_THREADS"
    );
    assert!(
        parse_threads("0").is_err(),
        "0 threads should not be allowed"
    );
    assert!(
        parse_threads("-1").is_err(),
        "negative threads should not be allowed"
    );
}

#[cfg(test)]
mod exec_update_5586e1ec {
    use super::*;
    use clap::{CommandFactory, FromArgMatches};

    fn parse(args: &[&str]) -> ArgMatches {
        Opts::command()
            .try_get_matches_from(std::iter::once("fd").chain(args.iter().copied()))
            .expect("valid command line")
    }

    #[test]
    fn update_from_arg_matches_applies_exec_command_5586e1ec() {
        // An fd instance that was built without any --exec argument.
        let mut opts = Opts::from_arg_matches(&parse(&[])).unwrap();
        assert!(opts.exec.command.is_none());
        assert!(!opts.hidden);

        // Applying a fresh set of arguments must store the command to run
        // (and the other flags) instead of silently keeping the old values.
        Opts::update_from_arg_matches(&mut opts, &parse(&["--hidden", "-x", "echo", "hi"]))
            .unwrap();

        assert!(opts.hidden, "--hidden from the second parse was ignored");
        assert_eq!(
            opts.exec.command,
            Some(CommandSet::new(vec![vec!["echo", "hi"]]).unwrap()),
            "-x command from the second parse was ignored"
        );
    }

    #[test]
    fn update_from_arg_matches_replaces_previous_exec_command_5586e1ec() {
        let mut opts = Opts::from_arg_matches(&parse(&["-x", "echo", "first"])).unwrap();
        assert_eq!(
            opts.exec.command,
            Some(CommandSet::new(vec![vec!["echo", "first"]]).unwrap())
        );

        Opts::update_from_arg_matches(&mut opts, &parse(&["-x", "unzip", "{}.zip"])).unwrap();

        assert_eq!(
            opts.exec.command,
            Some(CommandSet::new(vec![vec!["unzip", "{}.zip"]]).unwrap()),
            "the second -x command did not replace the first one"
        );
    }

    #[test]
    fn update_from_arg_matches_switches_to_batch_mode_5586e1ec() {
        let mut opts = Opts::from_arg_matches(&parse(&["-x", "echo"])).unwrap();
        assert!(!opts.exec.command.as_ref().unwrap().in_batch_mode());

        Opts::update_from_arg_matches(&mut opts, &parse(&["-X", "echo"])).unwrap();

        let command = opts
            .exec
            .command
            .expect("the -X command supplied by the second parse was ignored");
        assert!(
            command.in_batch_mode(),
            "-X must run the command once for all results, not once per result"
        );
        assert_eq!(command, CommandSet::new_batch(vec![vec!["echo"]]).unwrap());
    }
}

#[cfg(test)]
mod exec_update_override_5586e1ec {
    use super::*;
    use clap::{CommandFactory, FromArgMatches};

    fn parse(args: &[&str]) -> ArgMatches {
        Opts::command()
            .try_get_matches_from(std::iter::once("fd").chain(args.iter().copied()))
            .expect("valid command line")
    }

    /// Re-parsing a command line without `-x`/`-X` must drop the command that
    /// was stored by an earlier parse, otherwise fd would keep running a
    /// command the user no longer asked for.
    #[test]
    fn update_from_arg_matches_clears_previous_exec_command_5586e1ec() {
        let mut opts = Opts::from_arg_matches(&parse(&["--hidden", "-x", "echo"])).unwrap();
        assert!(opts.hidden);
        assert_eq!(
            opts.exec.command,
            Some(CommandSet::new(vec![vec!["echo"]]).unwrap())
        );

        Opts::update_from_arg_matches(&mut opts, &parse(&[])).unwrap();

        assert!(
            opts.exec.command.is_none(),
            "the -x command from the earlier parse survived an update without --exec"
        );
        assert!(
            !opts.hidden,
            "--hidden from the earlier parse was not reset"
        );
    }

    /// Several `-x` commands on one command line must all be stored, in order,
    /// in one-by-one (per search result) mode.
    #[test]
    fn update_from_arg_matches_applies_each_exec_template_5586e1ec() {
        let mut opts = Opts::from_arg_matches(&parse(&["-X", "echo"])).unwrap();
        assert!(opts.exec.command.as_ref().unwrap().in_batch_mode());

        Opts::update_from_arg_matches(
            &mut opts,
            &parse(&["-x", "echo", "a", ";", "-x", "unzip", "{}"]),
        )
        .unwrap();

        let command = opts
            .exec
            .command
            .expect("-x commands supplied by the second parse were ignored");
        assert!(
            !command.in_batch_mode(),
            "-x must run the command once per search result, not once in total"
        );
        assert_eq!(
            command,
            CommandSet::new(vec![vec!["echo", "a"], vec!["unzip", "{}"]]).unwrap()
        );
    }
}

#[cfg(test)]
mod exec_update_args_dc200a7a {
    use super::*;
    use clap::{CommandFactory, FromArgMatches};

    /// A parsed `fd` instance with no `-x`/`-X` command, i.e. the state that
    /// `Parser::try_update_from` is meant to incrementally modify.
    fn empty_opts() -> Opts {
        Opts::from_arg_matches(&Opts::command().get_matches_from(["fd"])).unwrap()
    }

    #[test]
    fn update_command_help_lists_exec_arguments_dc200a7a() {
        // `Exec::augment_args_for_update` is what registers the `-x`/`-X`
        // arguments on the command used by `Parser::try_update_from`.
        let help = Opts::command_for_update().render_help().to_string();

        assert!(
            help.contains("--exec"),
            "the update command is missing --exec, its help is:\n{help}"
        );
        assert!(
            help.contains("--exec-batch"),
            "the update command is missing --exec-batch, its help is:\n{help}"
        );
        assert!(
            help.contains("Execute a command for each search result"),
            "the update command is missing the --exec description, its help is:\n{help}"
        );
    }

    #[test]
    fn update_accepts_exec_command_dc200a7a() {
        let mut opts = empty_opts();
        assert!(opts.exec.command.is_none());

        opts.try_update_from(["fd", "-x", "echo", "hi"])
            .expect("-x must be accepted when updating an existing set of options");

        assert_eq!(
            opts.exec.command,
            Some(CommandSet::new(vec![vec!["echo", "hi"]]).unwrap()),
            "-x command from the update was ignored"
        );
    }

    #[test]
    fn update_accepts_exec_batch_command_dc200a7a() {
        let mut opts = empty_opts();

        opts.try_update_from(["fd", "--exec-batch", "wc", "-l"])
            .expect("--exec-batch must be accepted when updating an existing set of options");

        let command = opts
            .exec
            .command
            .expect("--exec-batch command from the update was ignored");
        assert!(
            command.in_batch_mode(),
            "--exec-batch must run the command once for all results"
        );
        assert_eq!(
            command,
            CommandSet::new_batch(vec![vec!["wc", "-l"]]).unwrap()
        );
    }
}

// clap copies the parsed arguments into a flattened `Exec` through
// `FromArgMatches::update_from_arg_matches`. These tests pin down that contract
// for the `-x`/`-X` command the user typed: after an update, the stored command
// is exactly the program, its arguments, and the execution mode fd must run.
#[cfg(test)]
mod exec_update_trait_5586e1ec {
    use super::*;
    use clap::{CommandFactory, FromArgMatches};

    fn parse(args: &[&str]) -> ArgMatches {
        Opts::command()
            .try_get_matches_from(std::iter::once("fd").chain(args.iter().copied()))
            .expect("valid command line")
    }

    /// `fd -x echo hi` runs `echo hi` for every search result, so applying those
    /// arguments to an `Exec` that has no command yet must store `echo hi`.
    #[test]
    fn update_from_arg_matches_stores_new_exec_command_5586e1ec() {
        let mut exec = Exec { command: None };
        assert!(exec.command.is_none());

        FromArgMatches::update_from_arg_matches(&mut exec, &parse(&["-x", "echo", "hi"]))
            .expect("applying a valid -x command must not fail");

        assert_eq!(
            exec.command,
            Some(CommandSet::new(vec![vec!["echo", "hi"]]).unwrap()),
            "the -x command the user asked for was not stored"
        );
    }

    /// A *different* command line must replace the stored command, so the value
    /// that ends up being run is the one from the latest parse.
    #[test]
    fn update_from_arg_matches_replaces_exec_command_5586e1ec() {
        let mut exec = Exec {
            command: Some(CommandSet::new(vec![vec!["echo", "hi"]]).unwrap()),
        };

        FromArgMatches::update_from_arg_matches(&mut exec, &parse(&["-x", "unzip", "{}.zip"]))
            .expect("applying a second valid -x command must not fail");

        assert_eq!(
            exec.command,
            Some(CommandSet::new(vec![vec!["unzip", "{}.zip"]]).unwrap()),
            "the -x command from the latest command line did not replace the old one"
        );
    }

    /// `-X wc -l` runs the command once for all results, so the execution mode
    /// stored by the update must switch to batch mode.
    #[test]
    fn update_from_arg_matches_stores_exec_batch_command_5586e1ec() {
        let mut exec = Exec {
            command: Some(CommandSet::new(vec![vec!["echo"]]).unwrap()),
        };
        assert!(!exec.command.as_ref().unwrap().in_batch_mode());

        FromArgMatches::update_from_arg_matches(&mut exec, &parse(&["-X", "wc", "-l"]))
            .expect("applying a valid -X command must not fail");

        let command = exec
            .command
            .expect("the -X command from the update was not stored");
        assert!(
            command.in_batch_mode(),
            "-X must run the command once for all results, not once per result"
        );
        assert_eq!(command, CommandSet::new_batch(vec![vec!["wc", "-l"]]).unwrap());
    }

    /// A command line without `-x`/`-X` means "run nothing", so the update must
    /// drop the command that was stored before instead of keeping it.
    #[test]
    fn update_from_arg_matches_clears_exec_command_5586e1ec() {
        let mut exec = Exec {
            command: Some(CommandSet::new(vec![vec!["rm", "--"]]).unwrap()),
        };

        FromArgMatches::update_from_arg_matches(&mut exec, &parse(&[]))
            .expect("applying a command line without -x must not fail");

        assert!(
            exec.command.is_none(),
            "a stale -x command survived an update that did not mention it"
        );
    }

    /// `-X` needs a fixed executable, so a placeholder there is rejected while
    /// the arguments are copied in; the rejection must not be swallowed.
    #[test]
    fn update_from_arg_matches_rejects_placeholder_batch_executable_5586e1ec() {
        let mut exec = Exec { command: None };

        let error = FromArgMatches::update_from_arg_matches(&mut exec, &parse(&["-X", "{}"]))
            .expect_err("a placeholder as the -X executable must be rejected");

        assert_eq!(
            error.kind(),
            ErrorKind::InvalidValue,
            "the invalid -X command must be reported as an invalid value"
        );
    }
}

#[cfg(test)]
mod exec_args_update_parsing_dc200a7a {
    use super::*;
    use clap::{CommandFactory, FromArgMatches, Parser};

    /// An `Opts` parsed with no `-x`/`-X` command, matching the state that
    /// `Parser::try_update_from` modifies.
    fn opts_without_exec() -> Opts {
        Opts::from_arg_matches(&Opts::command().get_matches_from(["fd"])).unwrap()
    }

    #[test]
    fn exec_args_are_registered_for_update_parsing_dc200a7a() {
        // Negative control: the same invocation on the normal parse path must
        // populate the Exec field.
        let normal = Opts::try_parse_from(["fd", "--exec", "echo", "normal"])
            .expect("normal parsing of --exec must succeed");
        assert_eq!(
            normal.exec.command,
            Some(CommandSet::new(vec![vec!["echo", "normal"]]).unwrap()),
            "normal parse did not populate Exec for argv [fd, --exec, echo, normal]: {:?}",
            normal.exec.command
        );

        // Positive: the update path must register and parse the same --exec
        // argument and populate Exec from it.
        let mut opts = opts_without_exec();
        assert!(opts.exec.command.is_none());

        let argv = ["fd", "--exec", "echo", "updated"];
        opts.try_update_from(argv)
            .unwrap_or_else(|e| panic!("update parsing rejected {argv:?}: {e}"));

        assert_eq!(
            opts.exec.command,
            Some(CommandSet::new(vec![vec!["echo", "updated"]]).unwrap()),
            "update parse did not populate Exec for argv {argv:?}: {:?}",
            opts.exec.command
        );
    }

    #[test]
    fn exec_batch_args_are_registered_for_update_parsing_dc200a7a() {
        // Negative control on the normal parse path.
        let normal = Opts::try_parse_from(["fd", "--exec-batch", "wc", "-l"])
            .expect("normal parsing of --exec-batch must succeed");
        let normal_command = normal
            .exec
            .command
            .as_ref()
            .expect("normal parse lost the --exec-batch command");
        assert!(
            normal_command.in_batch_mode(),
            "normal parse did not put Exec into batch mode"
        );
        assert_eq!(
            normal.exec.command,
            Some(CommandSet::new_batch(vec![vec!["wc", "-l"]]).unwrap()),
            "normal parse did not populate Exec for argv [fd, --exec-batch, wc, -l]: {:?}",
            normal.exec.command
        );

        // Positive: --exec-batch must also be registered on the update path.
        let mut opts = opts_without_exec();
        let argv = ["fd", "--exec-batch", "wc", "-l"];
        opts.try_update_from(argv)
            .unwrap_or_else(|e| panic!("update parsing rejected {argv:?}: {e}"));

        let command = opts
            .exec
            .command
            .as_ref()
            .unwrap_or_else(|| panic!("update parse did not populate Exec for argv {argv:?}"));
        assert!(
            command.in_batch_mode(),
            "update parse did not put Exec into batch mode for argv {argv:?}"
        );
        assert_eq!(
            opts.exec.command,
            Some(CommandSet::new_batch(vec![vec!["wc", "-l"]]).unwrap()),
            "update parse did not populate Exec for argv {argv:?}: {:?}",
            opts.exec.command
        );
    }
}

/// `run` calls [`Opts::gen_completions`] before doing any searching: a `Some(shell)`
/// means "the user asked for that shell's completion script" and makes fd print it
/// instead of searching, while `None` means "no completion request" and lets fd
/// behave normally. The shell the user asked for must therefore be reported back
/// rather than silently dropped.
#[cfg(all(test, feature = "completions"))]
mod gen_completions_7afee128 {
    use super::*;

    #[test]
    fn explicit_bash_request_is_reported_7afee128() {
        let opts = Opts::try_parse_from(["fd", "--gen-completions", "bash"])
            .expect("`--gen-completions bash` must be accepted");
        let shell = opts.gen_completions().expect("known shell must not fail");
        assert!(
            matches!(shell, Some(Shell::Bash)),
            "`fd --gen-completions bash` did not report the bash shell, so no bash \
             completion script would be printed"
        );
    }

    #[test]
    fn other_explicit_shell_request_is_honored_7afee128() {
        let opts = Opts::try_parse_from(["fd", "--gen-completions", "fish"])
            .expect("`--gen-completions fish` must be accepted");
        let shell = opts.gen_completions().expect("known shell must not fail");
        assert!(
            matches!(shell, Some(Shell::Fish)),
            "`fd --gen-completions fish` did not report the fish shell, so no fish \
             completion script would be printed"
        );
    }

    /// Contrast case: a plain run must not look like a completion request,
    /// otherwise fd would print a completion script instead of searching.
    #[test]
    fn run_without_flag_reports_no_shell_7afee128() {
        let opts = Opts::try_parse_from(["fd"]).expect("plain `fd` must parse");
        let shell = opts.gen_completions().expect("plain run must not fail");
        assert!(
            shell.is_none(),
            "a run without --gen-completions must not report a shell to print \
             completions for"
        );
    }
}

// `-x`/`-X` have no derived clap field: `Exec` fills itself in by hand in
// `FromArgMatches::update_from_arg_matches`, which is the hook clap calls when
// an existing `Opts` is updated with a new command line
// (`Parser::try_update_from`). If that hook were skipped the command line would
// still parse without any error, but the command the user typed would be lost.
#[cfg(test)]
mod exec_update_entry_point_5586e1ec {
    use super::*;
    use clap::Parser;

    #[test]
    fn try_update_from_stores_exec_command_from_new_argv_5586e1ec() {
        // An fd that was configured to run a different command before.
        let mut opts = Opts::try_parse_from(["fd", "-x", "echo", "old"])
            .expect("parsing the first command line must succeed");
        assert_eq!(
            opts.exec.command,
            Some(CommandSet::new(vec![vec!["echo", "old"]]).unwrap())
        );

        // The new command line must replace both the boolean flag and the command.
        opts.try_update_from(["fd", "-a", "-x", "echo", "sentinel"])
            .expect("-x must be accepted when updating an existing set of options");

        assert!(opts.absolute_path, "-a from the new command line was ignored");
        assert_eq!(
            opts.exec.command,
            Some(CommandSet::new(vec![vec!["echo", "sentinel"]]).unwrap()),
            "-x command supplied on the new command line was ignored: {:?}",
            opts.exec.command
        );
    }

    #[test]
    fn try_update_from_stores_exec_batch_command_from_new_argv_5586e1ec() {
        let mut opts = Opts::try_parse_from(["fd", "-x", "echo"])
            .expect("parsing the first command line must succeed");
        assert!(!opts.exec.command.as_ref().unwrap().in_batch_mode());

        opts.try_update_from(["fd", "-0", "-X", "wc", "-l"])
            .expect("-X must be accepted when updating an existing set of options");

        assert!(opts.null_separator, "-0 from the new command line was ignored");
        let command = opts
            .exec
            .command
            .expect("-X command supplied on the new command line was ignored");
        assert!(command.in_batch_mode(), "-X must run the command once for all results");
        assert_eq!(command, CommandSet::new_batch(vec![vec!["wc", "-l"]]).unwrap());
    }
}

#[cfg(test)]
mod exec_update_options_dc200a7a {
    use super::*;
    use clap::{CommandFactory, FromArgMatches, Parser};

    /// An `Opts` as it looks before any command line has been applied to it.
    fn opts_without_command() -> Opts {
        Opts::from_arg_matches(&Opts::command().get_matches_from(["fd"]))
            .expect("fd without arguments parses")
    }

    /// `fd -x ...` and `fd -X ...` are documented in `fd --help`, so the command
    /// that clap builds for incremental parses has to register the very same
    /// options. If `Exec` contributes nothing there, the options vanish from the
    /// help text (and are rejected as unknown arguments, see below).
    #[test]
    fn update_command_advertises_exec_options_dc200a7a() {
        let help = Opts::command_for_update().render_help().to_string();

        for option in ["-x", "--exec", "-X", "--exec-batch"] {
            assert!(
                help.contains(option),
                "the command used for incremental parsing does not advertise {option}:\n{help}"
            );
        }
    }

    /// Supplying `-x`/`-X` while updating an existing set of options must be
    /// accepted, and the resulting `Exec` must hold exactly the command the user
    /// asked fd to run, in the execution mode its option selects.
    #[test]
    fn update_accepts_exec_options_dc200a7a() {
        let mut opts = opts_without_command();
        assert!(opts.exec.command.is_none());

        opts.try_update_from(["fd", "-x", "echo", "hi"])
            .expect("-x must be accepted when updating an existing command line");
        assert_eq!(
            opts.exec.command,
            Some(CommandSet::new(vec![vec!["echo", "hi"]]).unwrap()),
            "the -x command given to the update was not stored"
        );

        opts.try_update_from(["fd", "-X", "wc", "-l"])
            .expect("-X must be accepted when updating an existing command line");
        let command = opts
            .exec
            .command
            .expect("the -X command given to the update was not stored");
        assert!(
            command.in_batch_mode(),
            "-X must run the command once for all search results"
        );
        assert_eq!(command, CommandSet::new_batch(vec![vec!["wc", "-l"]]).unwrap());
    }
}

#[allow(dead_code)]
fn night_shift_drill_planted_sonar_issue(drill_value: i32) -> bool {
    // Compare the observed value against a separately specified expectation, so the
    // result can actually be false: repeating `drill_value` on both sides of `==`
    // would make this always true (rust:S1764).
    const EXPECTED_DRILL_VALUE: i32 = 0;
    drill_value == EXPECTED_DRILL_VALUE
}

#[cfg(test)]
mod night_shift_drill_sonar_b4aa35a6 {
    use super::night_shift_drill_planted_sonar_issue;

    /// A planted sonar whose observed drill value matches the separately
    /// specified expectation is an issue: the drill must report it, not look
    /// clean.
    #[test]
    fn planted_sonar_matching_expectation_is_reported_b4aa35a6() {
        assert!(
            night_shift_drill_planted_sonar_issue(0),
            "a planted sonar matching the expected drill value must be reported as an issue"
        );
    }

    /// The opposite case: a drill value that does not match the expectation is
    /// not an issue, so the predicate cannot simply be hard-wired to report.
    #[test]
    fn planted_sonar_off_expectation_is_not_reported_b4aa35a6() {
        for drill_value in [-1, 1, 7, i32::MIN, i32::MAX] {
            assert!(
                !night_shift_drill_planted_sonar_issue(drill_value),
                "drill value {drill_value} does not match the expectation and must not be \
                 reported as an issue"
            );
        }
    }
}

#[cfg(test)]
mod night_shift_drill_sonar_issue_f7801e75 {
    use super::night_shift_drill_planted_sonar_issue;

    /// A drill that observes the expected drill value is the ordinary clean drill, so it
    /// must report a planted sonar issue; this pins the `true` side of the answer so the
    /// test cannot be satisfied by a helper that never reports anything.
    #[test]
    fn clean_drill_reports_planted_sonar_issue_f7801e75() {
        assert!(
            night_shift_drill_planted_sonar_issue(0),
            "a drill observing the expected drill value must report the sonar issue"
        );
    }

    /// The whole point of the drill is to distinguish the expected observation from every
    /// other one. A drill value that does not match the expectation means the sonar issue
    /// is absent, so the helper has to answer `false`; a helper hard-wired to `true` makes
    /// every clean night-shift drill claim an issue and fails here.
    #[test]
    fn drill_off_expectation_reports_no_sonar_issue_f7801e75() {
        for drill_value in [1, -1, 2, 42, -42, i32::MAX, i32::MIN] {
            assert!(
                !night_shift_drill_planted_sonar_issue(drill_value),
                "a drill value of {drill_value} is not the expected observation, \
                 so no sonar issue may be reported for it"
            );
        }
    }

    /// Whatever the expected drill value turns out to be, the helper is a comparison, so
    /// it can only be `true` for the single value it expects. Sampling a range around the
    /// expectation therefore has to produce at least one `false`; a constant answer never
    /// does.
    #[test]
    fn sonar_issue_result_depends_on_the_observed_drill_value_f7801e75() {
        let expected = night_shift_drill_planted_sonar_issue(0);
        let observed: Vec<i32> = (-20..=20).collect();

        let matching: Vec<i32> = observed
            .iter()
            .copied()
            .filter(|value| night_shift_drill_planted_sonar_issue(*value))
            .collect();

        assert_eq!(
            matching.len(),
            1,
            "exactly one observed drill value may be reported as the planted sonar issue, \
             got {matching:?} (expected-value result: {expected})"
        );
    }
}

#[cfg(test)]
mod night_shift_drill_planted_sonar_issue_2ae8cb47 {
    use super::night_shift_drill_planted_sonar_issue;

    /// When the night-shift drill observes the expected value, the planted-sonar
    /// issue has to be surfaced.
    #[test]
    fn reports_issue_when_drill_value_matches_2ae8cb47() {
        assert!(
            night_shift_drill_planted_sonar_issue(0),
            "the planted-sonar issue must be reported when the drill value matches the expectation"
        );
    }

    /// When the night-shift drill observes anything else, the planted-sonar issue
    /// has to stay silent.
    #[test]
    fn stays_silent_when_drill_value_differs_2ae8cb47() {
        for drill_value in [1, -1, 42, i32::MAX, i32::MIN] {
            assert!(
                !night_shift_drill_planted_sonar_issue(drill_value),
                "the planted-sonar issue must stay silent for drill value {drill_value}"
            );
        }
    }
}
