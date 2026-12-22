mod testenv;

#[cfg(unix)]
use nix::unistd::{Gid, Group, Uid, User};
use std::fs;
use std::io::Write;
use std::path::Path;
use std::time::{Duration, SystemTime};
use test_case::test_case;

use jiff::Timestamp;
use normpath::PathExt;
use regex::escape;

use crate::testenv::TestEnv;

static DEFAULT_DIRS: &[&str] = &["one/two/three", "one/two/three/directory_foo"];

static DEFAULT_FILES: &[&str] = &[
    "a.foo",
    "one/b.foo",
    "one/two/c.foo",
    "one/two/C.Foo2",
    "one/two/three/d.foo",
    "fdignored.foo",
    "gitignored.foo",
    ".hidden.foo",
    "e1 e2",
];

#[allow(clippy::let_and_return)]
fn get_absolute_root_path(env: &TestEnv) -> String {
    let path = env
        .test_root()
        .normalize()
        .expect("absolute path")
        .as_path()
        .to_str()
        .expect("string")
        .to_string();

    #[cfg(windows)]
    let path = path.trim_start_matches(r"\\?\").to_string();

    path
}

#[cfg(test)]
fn get_test_env_with_abs_path(dirs: &[&'static str], files: &[&'static str]) -> (TestEnv, String) {
    let env = TestEnv::new(dirs, files);
    let root_path = get_absolute_root_path(&env);
    (env, root_path)
}

#[cfg(test)]
fn create_file_with_size<P: AsRef<Path>>(path: P, size_in_bytes: usize) {
    let content = "#".repeat(size_in_bytes);
    let mut f = fs::File::create::<P>(path).unwrap();
    f.write_all(content.as_bytes()).unwrap();
}

/// Simple test
#[test]
fn test_simple() {
    let te = TestEnv::new(DEFAULT_DIRS, DEFAULT_FILES);

    te.assert_output(&["a.foo"], "a.foo");
    te.assert_output(&["b.foo"], "one/b.foo");
    te.assert_output(&["d.foo"], "one/two/three/d.foo");

    te.assert_output(
        &["foo"],
        "a.foo
        one/b.foo
        one/two/c.foo
        one/two/C.Foo2
        one/two/three/d.foo
        one/two/three/directory_foo/",
    );
}

static AND_EXTRA_FILES: &[&str] = &[
    "a.foo",
    "one/b.foo",
    "one/two/c.foo",
    "one/two/C.Foo2",
    "one/two/three/baz-quux",
    "one/two/three/Baz-Quux2",
    "one/two/three/d.foo",
    "fdignored.foo",
    "gitignored.foo",
    ".hidden.foo",
    "A-B.jpg",
    "A-C.png",
    "B-A.png",
    "B-C.png",
    "C-A.jpg",
    "C-B.png",
    "e1 e2",
];

/// AND test
#[test]
fn test_and_basic() {
    let te = TestEnv::new(DEFAULT_DIRS, AND_EXTRA_FILES);

    te.assert_output(
        &["foo", "--and", "c"],
        "one/two/C.Foo2
        one/two/c.foo
        one/two/three/directory_foo/",
    );

    te.assert_output(
        &["f", "--and", "[ad]", "--and", "[_]"],
        "one/two/three/directory_foo/",
    );

    te.assert_output(
        &["f", "--and", "[ad]", "--and", "[.]"],
        "a.foo
        one/two/three/d.foo",
    );

    te.assert_output(&["Foo", "--and", "C"], "one/two/C.Foo2");

    te.assert_output(&["foo", "--and", "asdasdasdsadasd"], "");
}

#[test]
fn test_and_empty_pattern() {
    let te = TestEnv::new(DEFAULT_DIRS, AND_EXTRA_FILES);
    te.assert_output(&["Foo", "--and", "2", "--and", ""], "one/two/C.Foo2");
}

#[test]
fn test_and_bad_pattern() {
    let te = TestEnv::new(DEFAULT_DIRS, AND_EXTRA_FILES);

    te.assert_failure(&["Foo", "--and", "2", "--and", "[", "--and", "C"]);
    te.assert_failure(&["Foo", "--and", "[", "--and", "2", "--and", "C"]);
    te.assert_failure(&["Foo", "--and", "2", "--and", "C", "--and", "["]);
    te.assert_failure(&["[", "--and", "2", "--and", "C", "--and", "Foo"]);
}

#[test]
fn test_and_pattern_starts_with_dash() {
    let te = TestEnv::new(DEFAULT_DIRS, AND_EXTRA_FILES);

    te.assert_output(
        &["baz", "--and", "quux"],
        "one/two/three/Baz-Quux2
        one/two/three/baz-quux",
    );
    te.assert_output(
        &["baz", "--and", "-"],
        "one/two/three/Baz-Quux2
        one/two/three/baz-quux",
    );
    te.assert_output(
        &["Quu", "--and", "x", "--and", "-"],
        "one/two/three/Baz-Quux2",
    );
}

#[test]
fn test_and_plus_extension() {
    let te = TestEnv::new(DEFAULT_DIRS, AND_EXTRA_FILES);

    te.assert_output(
        &[
            "A",
            "--and",
            "B",
            "--extension",
            "jpg",
            "--extension",
            "png",
        ],
        "A-B.jpg
        B-A.png",
    );

    te.assert_output(
        &[
            "A",
            "--extension",
            "jpg",
            "--and",
            "B",
            "--extension",
            "png",
        ],
        "A-B.jpg
        B-A.png",
    );
}

#[test]
fn test_and_plus_type() {
    let te = TestEnv::new(DEFAULT_DIRS, AND_EXTRA_FILES);

    te.assert_output(
        &["c", "--type", "d", "--and", "foo"],
        "one/two/three/directory_foo/",
    );

    te.assert_output(
        &["c", "--type", "f", "--and", "foo"],
        "one/two/C.Foo2
        one/two/c.foo",
    );
}

#[test]
fn test_and_plus_glob() {
    let te = TestEnv::new(DEFAULT_DIRS, AND_EXTRA_FILES);

    te.assert_output(&["*foo", "--glob", "--and", "c*"], "one/two/c.foo");
}

#[test]
fn test_and_plus_fixed_strings() {
    let te = TestEnv::new(DEFAULT_DIRS, AND_EXTRA_FILES);

    te.assert_output(
        &["foo", "--fixed-strings", "--and", "c", "--and", "."],
        "one/two/c.foo
        one/two/C.Foo2",
    );

    te.assert_output(
        &["foo", "--fixed-strings", "--and", "[c]", "--and", "."],
        "",
    );

    te.assert_output(
        &["Foo", "--fixed-strings", "--and", "C", "--and", "."],
        "one/two/C.Foo2",
    );
}

#[test]
fn test_and_plus_ignore_case() {
    let te = TestEnv::new(DEFAULT_DIRS, AND_EXTRA_FILES);

    te.assert_output(
        &["Foo", "--ignore-case", "--and", "C", "--and", "[.]"],
        "one/two/C.Foo2
        one/two/c.foo",
    );
}

#[test]
fn test_and_plus_case_sensitive() {
    let te = TestEnv::new(DEFAULT_DIRS, AND_EXTRA_FILES);

    te.assert_output(
        &["foo", "--case-sensitive", "--and", "c", "--and", "[.]"],
        "one/two/c.foo",
    );
}

#[test]
fn test_and_plus_full_path() {
    let te = TestEnv::new(DEFAULT_DIRS, AND_EXTRA_FILES);

    te.assert_output(
        &[
            "three",
            "--full-path",
            "--and",
            "_foo",
            "--and",
            r"[/\\]dir",
        ],
        "one/two/three/directory_foo/",
    );

    te.assert_output(
        &[
            "three",
            "--full-path",
            "--and",
            r"[/\\]two",
            "--and",
            r"[/\\]dir",
        ],
        "one/two/three/directory_foo/",
    );
}

/// Test each pattern type with an empty pattern.
#[test]
fn test_empty_pattern() {
    let te = TestEnv::new(DEFAULT_DIRS, DEFAULT_FILES);
    let expected = "a.foo
    e1 e2
    one/
    one/b.foo
    one/two/
    one/two/c.foo
    one/two/C.Foo2
    one/two/three/
    one/two/three/d.foo
    one/two/three/directory_foo/
    symlink";

    te.assert_output(&["--regex"], expected);
    te.assert_output(&["--fixed-strings"], expected);
    te.assert_output(&["--glob"], expected);
}

/// Test multiple directory searches
#[test]
fn test_multi_file() {
    let dirs = &["test1", "test2"];
    let files = &["test1/a.foo", "test1/b.foo", "test2/a.foo"];
    let te = TestEnv::new(dirs, files);
    te.assert_output(
        &["a.foo", "test1", "test2"],
        "test1/a.foo
        test2/a.foo",
    );

    te.assert_output(
        &["", "test1", "test2"],
        "test1/a.foo
        test2/a.foo
        test1/b.foo",
    );

    te.assert_output(&["a.foo", "test1"], "test1/a.foo");

    te.assert_output(&["b.foo", "test1", "test2"], "test1/b.foo");
}

/// Test search over multiple directory with missing
#[test]
fn test_multi_file_with_missing() {
    let dirs = &["real"];
    let files = &["real/a.foo", "real/b.foo"];
    let te = TestEnv::new(dirs, files);
    te.assert_output(&["a.foo", "real", "fake"], "real/a.foo");

    te.assert_error(
        &["a.foo", "real", "fake"],
        "[fd error]: Search path \"fake\" is not a directory.",
    );

    te.assert_output(
        &["", "real", "fake"],
        "real/a.foo
        real/b.foo",
    );

    te.assert_output(
        &["", "real", "fake1", "fake2"],
        "real/a.foo
        real/b.foo",
    );

    te.assert_error(
        &["", "real", "fake1", "fake2"],
        "[fd error]: Search path \"fake1\" is not a directory.
        [fd error]: Search path \"fake2\" is not a directory.",
    );

    te.assert_failure_with_error(
        &["", "fake1", "fake2"],
        "[fd error]: Search path \"fake1\" is not a directory.
        [fd error]: Search path \"fake2\" is not a directory.
        [fd error]: No valid search paths given.",
    );
}

/// Without --full-path, a pattern containing '/' should always produce the
/// path-separator diagnostic, even if the pattern does not name an existing
/// directory. Before the fix for sharkdp/fd#1873 this only fired when the
/// pattern happened to resolve to a real directory, so the common typo of
/// pasting a full path silently returned zero matches.
#[test]
fn test_pattern_with_forward_slash_is_rejected() {
    let te = TestEnv::new(DEFAULT_DIRS, DEFAULT_FILES);

    // Pattern that is NOT a real directory; old behaviour: no warning.
    te.assert_failure_with_error(
        &["nonexistent/path"],
        "[fd error]: The search pattern 'nonexistent/path' contains a path-separation character and will not lead to any search results.",
    );

    // Pattern that IS a real directory; old behaviour: warning. Must still fire.
    te.assert_failure_with_error(
        &["one/two/three"],
        "[fd error]: The search pattern 'one/two/three' contains a path-separation character and will not lead to any search results.",
    );
}

/// --full-path is the user's explicit opt-in to regex-over-full-path matching,
/// so a path-separation character in the pattern is expected and must not
/// trigger the diagnostic.
///
/// Gated off Windows: the actual match is regex-over-the-full-path, so a
/// forward-slash pattern only matches Unix-style paths. On Windows the OS
/// uses `\` and `one/two/c` (as a literal regex) does not match a real
/// entry — the behaviour this test is pinning (the diagnostic does not
/// fire) is covered by the fact that the invocation does not error.
#[test]
#[cfg(not(windows))]
fn test_pattern_with_forward_slash_allowed_with_full_path() {
    let te = TestEnv::new(DEFAULT_DIRS, DEFAULT_FILES);

    te.assert_output(
        &["--full-path", "one/two/c"],
        "one/two/c.foo
        one/two/C.Foo2",
    );
}

/// `--and` patterns are matched against the file name exactly like the primary
/// pattern, so a path separator in any of them is the same silent "no results"
/// footgun and must trigger the same diagnostic. Regression for the sibling of
/// #1873 left unchecked by #1975 (only the positional pattern was validated).
#[test]
fn test_and_pattern_with_forward_slash_is_rejected() {
    let te = TestEnv::new(DEFAULT_DIRS, DEFAULT_FILES);

    // Clean primary pattern, but a `--and` pattern carrying a path separator.
    te.assert_failure_with_error(
        &["foo", "--and", "nonexistent/path"],
        "[fd error]: The search pattern 'nonexistent/path' contains a path-separation character and will not lead to any search results.",
    );

    // `--full-path` is the explicit opt-in and must still suppress the
    // diagnostic for `--and` patterns too (the invocation runs and matches
    // instead of erroring on the path separator).
    #[cfg(not(windows))]
    te.assert_output(
        &["--full-path", "one/two/c", "--and", "two/c"],
        "one/two/c.foo
        one/two/C.Foo2",
    );
}

/// Explicit root path
#[test]
fn test_explicit_root_path() {
    let te = TestEnv::new(DEFAULT_DIRS, DEFAULT_FILES);

    te.assert_output(
        &["foo", "one"],
        "one/b.foo
        one/two/c.foo
        one/two/C.Foo2
        one/two/three/d.foo
        one/two/three/directory_foo/",
    );

    te.assert_output(
        &["foo", "one/two/three"],
        "one/two/three/d.foo
        one/two/three/directory_foo/",
    );

    te.assert_output_subdirectory(
        "one/two/",
        &["foo", "../../"],
        "../../a.foo
        ../../one/b.foo
        ../../one/two/c.foo
        ../../one/two/C.Foo2
        ../../one/two/three/d.foo
        ../../one/two/three/directory_foo/",
    );

    te.assert_output_subdirectory(
        "one/two/three",
        &["", ".."],
        "../c.foo
        ../C.Foo2
        ../three/
        ../three/d.foo
        ../three/directory_foo/",
    );
}

#[test]
fn test_single_dash_root_path() {
    let te = TestEnv::new(&["-"], &["-/foo"]);

    te.assert_output(&[".", "-"], "./-/foo");
}

/// Regex searches
#[test]
fn test_regex_searches() {
    let te = TestEnv::new(DEFAULT_DIRS, DEFAULT_FILES);

    te.assert_output(
        &["[a-c].foo"],
        "a.foo
        one/b.foo
        one/two/c.foo
        one/two/C.Foo2",
    );

    te.assert_output(
        &["--case-sensitive", "[a-c].foo"],
        "a.foo
        one/b.foo
        one/two/c.foo",
    );
}

/// Smart case
#[test]
fn test_smart_case() {
    let te = TestEnv::new(DEFAULT_DIRS, DEFAULT_FILES);

    te.assert_output(
        &["c.foo"],
        "one/two/c.foo
        one/two/C.Foo2",
    );

    te.assert_output(&["C.Foo"], "one/two/C.Foo2");

    te.assert_output(&["Foo"], "one/two/C.Foo2");

    // Only literal uppercase chars should trigger case sensitivity.
    te.assert_output(
        &["\\Ac"],
        "one/two/c.foo
        one/two/C.Foo2",
    );
    te.assert_output(&["\\AC"], "one/two/C.Foo2");
}

#[test]
fn test_smart_case_inline_flags_and_patterns() {
    let te = TestEnv::new(&[], &["foo-bar-1", "foo-BAR-2", "FOO-BAR-3"]);
    let all = "FOO-BAR-3\nfoo-BAR-2\nfoo-bar-1";

    te.assert_output(&["foo", "--and", "bar"], all);
    te.assert_output(&["(?i)foo", "--and", "bar"], all);
    te.assert_output(&["foo", "--and", "(?i)bar"], all);
    te.assert_output(&["(?i:foo)", "--and", "bar"], all);
    te.assert_output(&["--ignore-case", "(?i)foo", "--and", "bar"], all);
    te.assert_output(
        &["--case-sensitive", "(?i)foo", "--and", "bar"],
        "foo-bar-1",
    );
    te.assert_output(&["(?i)Foo", "--and", "bar"], "foo-bar-1");
}

/// Case sensitivity (--case-sensitive)
#[test]
fn test_case_sensitive() {
    let te = TestEnv::new(DEFAULT_DIRS, DEFAULT_FILES);

    te.assert_output(&["--case-sensitive", "c.foo"], "one/two/c.foo");

    te.assert_output(&["--case-sensitive", "C.Foo"], "one/two/C.Foo2");

    te.assert_output(
        &["--ignore-case", "--case-sensitive", "C.Foo"],
        "one/two/C.Foo2",
    );
}

/// Case insensitivity (--ignore-case)
#[test]
fn test_case_insensitive() {
    let te = TestEnv::new(DEFAULT_DIRS, DEFAULT_FILES);

    te.assert_output(
        &["--ignore-case", "C.Foo"],
        "one/two/c.foo
        one/two/C.Foo2",
    );

    te.assert_output(
        &["--case-sensitive", "--ignore-case", "C.Foo"],
        "one/two/c.foo
        one/two/C.Foo2",
    );
}

/// Glob-based searches (--glob)
#[test]
fn test_glob_searches() {
    let te = TestEnv::new(DEFAULT_DIRS, DEFAULT_FILES);

    te.assert_output(
        &["--glob", "*.foo"],
        "a.foo
        one/b.foo
        one/two/c.foo
        one/two/three/d.foo",
    );

    te.assert_output(
        &["--glob", "[a-c].foo"],
        "a.foo
        one/b.foo
        one/two/c.foo",
    );

    te.assert_output(
        &["--glob", "[a-c].foo*"],
        "a.foo
        one/b.foo
        one/two/C.Foo2
        one/two/c.foo",
    );
}

/// Glob-based searches (--glob) in combination with full path searches (--full-path)
#[test]
fn test_full_path_glob_searches() {
    let te = TestEnv::new(DEFAULT_DIRS, DEFAULT_FILES);

    te.assert_output(
        &["--glob", "--full-path", "**/one/**/*.foo"],
        "one/b.foo
        one/two/c.foo
        one/two/three/d.foo",
    );

    te.assert_output(
        &["--glob", "--full-path", "**/one/*/*.foo"],
        " one/two/c.foo",
    );

    te.assert_output(
        &["--glob", "--full-path", "**/one/*/*/*.foo"],
        " one/two/three/d.foo",
    );
}

#[test]
fn test_smart_case_glob_searches() {
    let te = TestEnv::new(DEFAULT_DIRS, DEFAULT_FILES);

    te.assert_output(
        &["--glob", "c.foo*"],
        "one/two/C.Foo2
        one/two/c.foo",
    );

    te.assert_output(&["--glob", "C.Foo*"], "one/two/C.Foo2");
    te.assert_output(&["--glob", "*.Foo*"], "one/two/C.Foo2");
}

/// Glob-based searches (--glob) in combination with --case-sensitive
#[test]
fn test_case_sensitive_glob_searches() {
    let te = TestEnv::new(DEFAULT_DIRS, DEFAULT_FILES);

    te.assert_output(&["--glob", "--case-sensitive", "c.foo*"], "one/two/c.foo");
}

/// Glob-based searches (--glob) in combination with --extension
#[test]
fn test_glob_searches_with_extension() {
    let te = TestEnv::new(DEFAULT_DIRS, DEFAULT_FILES);

    te.assert_output(
        &["--glob", "--extension", "foo2", "[a-z].*"],
        "one/two/C.Foo2",
    );
}

/// Make sure that --regex overrides --glob
#[test]
fn test_regex_overrides_glob() {
    let te = TestEnv::new(DEFAULT_DIRS, DEFAULT_FILES);

    te.assert_output(&["--glob", "--regex", "Foo2$"], "one/two/C.Foo2");
}

/// Full path search (--full-path)
#[test]
fn test_full_path() {
    let te = TestEnv::new(DEFAULT_DIRS, DEFAULT_FILES);

    let root = te.system_root();
    let prefix = escape(&root.to_string_lossy());

    te.assert_output(
        &["--full-path", &format!("^{prefix}.*three.*foo$")],
        "one/two/three/d.foo
        one/two/three/directory_foo/",
    );
}

/// Hidden files (--hidden)
#[test]
fn test_hidden() {
    let te = TestEnv::new(DEFAULT_DIRS, DEFAULT_FILES);

    te.assert_output(
        &["--hidden", "foo"],
        ".hidden.foo
        a.foo
        one/b.foo
        one/two/c.foo
        one/two/C.Foo2
        one/two/three/d.foo
        one/two/three/directory_foo/",
    );
}

/// Hidden file attribute on Windows
#[cfg(windows)]
#[test]
fn test_hidden_file_attribute() {
    use std::os::windows::fs::OpenOptionsExt;

    let te = TestEnv::new(DEFAULT_DIRS, DEFAULT_FILES);

    // https://docs.microsoft.com/en-us/windows/win32/api/fileapi/nf-fileapi-setfileattributesa
    const FILE_ATTRIBUTE_HIDDEN: u32 = 2;

    fs::OpenOptions::new()
        .create(true)
        .write(true)
        .attributes(FILE_ATTRIBUTE_HIDDEN)
        .open(te.test_root().join("hidden-file.txt"))
        .unwrap();

    te.assert_output(&["--hidden", "hidden-file.txt"], "hidden-file.txt");
    te.assert_output(&["hidden-file.txt"], "");
}

/// Ignored files (--no-ignore)
#[test]
fn test_no_ignore() {
    let te = TestEnv::new(DEFAULT_DIRS, DEFAULT_FILES);

    te.assert_output(
        &["--no-ignore", "foo"],
        "a.foo
        fdignored.foo
        gitignored.foo
        one/b.foo
        one/two/c.foo
        one/two/C.Foo2
        one/two/three/d.foo
        one/two/three/directory_foo/",
    );

    te.assert_output(
        &["--hidden", "--no-ignore", "foo"],
        ".hidden.foo
        a.foo
        fdignored.foo
        gitignored.foo
        one/b.foo
        one/two/c.foo
        one/two/C.Foo2
        one/two/three/d.foo
        one/two/three/directory_foo/",
    );
}

/// .gitignore and .fdignore
#[test]
fn test_gitignore_and_fdignore() {
    let files = &[
        "ignored-by-nothing",
        "ignored-by-fdignore",
        "ignored-by-gitignore",
        "ignored-by-both",
    ];
    let te = TestEnv::new(&[], files);

    fs::File::create(te.test_root().join(".fdignore"))
        .unwrap()
        .write_all(b"ignored-by-fdignore\nignored-by-both")
        .unwrap();

    fs::File::create(te.test_root().join(".gitignore"))
        .unwrap()
        .write_all(b"ignored-by-gitignore\nignored-by-both")
        .unwrap();

    te.assert_output(&["ignored"], "ignored-by-nothing");

    te.assert_output(
        &["--no-ignore-vcs", "ignored"],
        "ignored-by-nothing
        ignored-by-gitignore",
    );

    te.assert_output(
        &["--no-ignore", "ignored"],
        "ignored-by-nothing
        ignored-by-fdignore
        ignored-by-gitignore
        ignored-by-both",
    );
}

/// Ignore parent ignore files (--no-ignore-parent)
#[test]
fn test_no_ignore_parent() {
    let dirs = &["inner"];
    let files = &[
        "inner/parent-ignored",
        "inner/child-ignored",
        "inner/not-ignored",
    ];
    let te = TestEnv::new(dirs, files);

    // Ignore 'parent-ignored' in root
    fs::File::create(te.test_root().join(".gitignore"))
        .unwrap()
        .write_all(b"parent-ignored")
        .unwrap();
    // Ignore 'child-ignored' in inner
    fs::File::create(te.test_root().join("inner/.gitignore"))
        .unwrap()
        .write_all(b"child-ignored")
        .unwrap();

    te.assert_output_subdirectory("inner", &[], "not-ignored");

    te.assert_output_subdirectory(
        "inner",
        &["--no-ignore-parent"],
        "parent-ignored
        not-ignored",
    );
}

/// Ignore parent ignore files (--no-ignore-parent) with an inner git repo
#[test]
fn test_no_ignore_parent_inner_git() {
    let dirs = &["inner"];
    let files = &[
        "inner/parent-ignored",
        "inner/child-ignored",
        "inner/not-ignored",
    ];
    let te = TestEnv::new(dirs, files);

    // Make the inner folder also appear as a git repo
    fs::create_dir_all(te.test_root().join("inner/.git")).unwrap();

    // Ignore 'parent-ignored' in root
    fs::File::create(te.test_root().join(".gitignore"))
        .unwrap()
        .write_all(b"parent-ignored")
        .unwrap();
    // Ignore 'child-ignored' in inner
    fs::File::create(te.test_root().join("inner/.gitignore"))
        .unwrap()
        .write_all(b"child-ignored")
        .unwrap();

    te.assert_output_subdirectory(
        "inner",
        &[],
        "not-ignored
        parent-ignored",
    );

    te.assert_output_subdirectory(
        "inner",
        &["--no-ignore-parent"],
        "not-ignored
        parent-ignored",
    );
}

/// Precedence of .fdignore files
#[test]
fn test_custom_ignore_precedence() {
    let dirs = &["inner"];
    let files = &["inner/foo"];
    let te = TestEnv::new(dirs, files);

    // Ignore 'foo' via .gitignore
    fs::File::create(te.test_root().join("inner/.gitignore"))
        .unwrap()
        .write_all(b"foo")
        .unwrap();

    // Whitelist 'foo' via .fdignore
    fs::File::create(te.test_root().join(".fdignore"))
        .unwrap()
        .write_all(b"!foo")
        .unwrap();

    te.assert_output(&["foo"], "inner/foo");

    te.assert_output(&["--no-ignore-vcs", "foo"], "inner/foo");

    te.assert_output(&["--no-ignore", "foo"], "inner/foo");
}

/// Don't require git to respect gitignore (--no-require-git)
#[test]
fn test_respect_ignore_files() {
    let te = TestEnv::new(DEFAULT_DIRS, DEFAULT_FILES);

    // Not in a git repo anymore
    fs::remove_dir(te.test_root().join(".git")).unwrap();

    // don't respect gitignore because we're not in a git repo
    te.assert_output(
        &["foo"],
        "a.foo
        gitignored.foo
        one/b.foo
        one/two/c.foo
        one/two/C.Foo2
        one/two/three/d.foo
        one/two/three/directory_foo/",
    );

    // respect gitignore because we set `--no-require-git`
    te.assert_output(
        &["--no-require-git", "foo"],
        "a.foo
        one/b.foo
        one/two/c.foo
        one/two/C.Foo2
        one/two/three/d.foo
        one/two/three/directory_foo/",
    );

    // make sure overriding works
    te.assert_output(
        &["--no-require-git", "--require-git", "foo"],
        "a.foo
        gitignored.foo
        one/b.foo
        one/two/c.foo
        one/two/C.Foo2
        one/two/three/d.foo
        one/two/three/directory_foo/",
    );

    te.assert_output(
        &["--no-require-git", "--no-ignore", "foo"],
        "a.foo
        gitignored.foo
        fdignored.foo
        one/b.foo
        one/two/c.foo
        one/two/C.Foo2
        one/two/three/d.foo
        one/two/three/directory_foo/",
    );
}

/// VCS ignored files (--no-ignore-vcs)
#[test]
fn test_no_ignore_vcs() {
    let te = TestEnv::new(DEFAULT_DIRS, DEFAULT_FILES);

    te.assert_output(
        &["--no-ignore-vcs", "foo"],
        "a.foo
        gitignored.foo
        one/b.foo
        one/two/c.foo
        one/two/C.Foo2
        one/two/three/d.foo
        one/two/three/directory_foo/",
    );
}

/// Test that --no-ignore-vcs still respects .fdignored in parent directory
#[test]
fn test_no_ignore_vcs_child_dir() {
    let te = TestEnv::new(
        &["inner"],
        &["inner/fdignored.foo", "inner/foo", "inner/gitignored.foo"],
    );

    te.assert_output_subdirectory(
        "inner",
        &["--no-ignore-vcs", "foo"],
        "foo
        gitignored.foo",
    );
}

/// Custom ignore files (--ignore-file)
#[test]
fn test_custom_ignore_files() {
    let te = TestEnv::new(DEFAULT_DIRS, DEFAULT_FILES);

    // Ignore 'C.Foo2' and everything in 'three'.
    fs::File::create(te.test_root().join("custom.ignore"))
        .unwrap()
        .write_all(b"C.Foo2\nthree")
        .unwrap();

    te.assert_output(
        &["--ignore-file", "custom.ignore", "foo"],
        "a.foo
        one/b.foo
        one/two/c.foo",
    );
}

/// Ignored files with ripgrep aliases (-u / -uu)
#[test]
fn test_no_ignore_aliases() {
    let te = TestEnv::new(DEFAULT_DIRS, DEFAULT_FILES);

    te.assert_output(
        &["-u", "foo"],
        ".hidden.foo
        a.foo
        fdignored.foo
        gitignored.foo
        one/b.foo
        one/two/c.foo
        one/two/C.Foo2
        one/two/three/d.foo
        one/two/three/directory_foo/",
    );
}

#[cfg(not(windows))]
#[test]
fn test_global_ignore() {
    let te = TestEnv::new(DEFAULT_DIRS, DEFAULT_FILES).global_ignore_file("one");
    te.assert_output(
        &[],
        "a.foo
    e1 e2
    symlink",
    );
}

#[cfg(not(windows))]
#[test_case("--unrestricted", ".hidden.foo
a.foo
fdignored.foo
gitignored.foo
one/b.foo
one/two/c.foo
one/two/C.Foo2
one/two/three/d.foo
one/two/three/directory_foo/"; "unrestricted")]
#[test_case("--no-ignore", "a.foo
fdignored.foo
gitignored.foo
one/b.foo
one/two/c.foo
one/two/C.Foo2
one/two/three/d.foo
one/two/three/directory_foo/"; "no-ignore")]
#[test_case("--no-global-ignore-file", "a.foo
one/b.foo
one/two/c.foo
one/two/C.Foo2
one/two/three/d.foo
one/two/three/directory_foo/"; "no-global-ignore-file")]
fn test_no_global_ignore(flag: &str, expected_output: &str) {
    let te = TestEnv::new(DEFAULT_DIRS, DEFAULT_FILES).global_ignore_file("one");
    te.assert_output(&[flag, "foo"], expected_output);
}

/// Symlinks (--follow)
#[test]
fn test_follow() {
    let te = TestEnv::new(DEFAULT_DIRS, DEFAULT_FILES);

    te.assert_output(
        &["--follow", "c.foo"],
        "one/two/c.foo
        one/two/C.Foo2
        symlink/c.foo
        symlink/C.Foo2",
    );
}

// File system boundaries (--one-file-system)
// Limited to Unix because, to the best of my knowledge, there is no easy way to test a use case
// file systems mounted into the tree on Windows.
// Not limiting depth causes massive delay under Darwin, see BurntSushi/ripgrep#1429
#[test]
#[cfg(unix)]
fn test_file_system_boundaries() {
    // Helper function to get the device ID for a given path
    // Inspired by https://github.com/BurntSushi/ripgrep/blob/8892bf648cfec111e6e7ddd9f30e932b0371db68/ignore/src/walk.rs#L1693
    fn device_num(path: impl AsRef<Path>) -> u64 {
        use std::os::unix::fs::MetadataExt;

        path.as_ref().metadata().map(|md| md.dev()).unwrap()
    }

    // Can't simulate file system boundaries
    let te = TestEnv::new(&[], &[]);

    let dev_null = Path::new("/dev/null");

    // /dev/null should exist in all sane Unixes. Skip if it doesn't exist for some reason.
    // Also skip should it be on the same device as the root partition for some reason.
    if !dev_null.is_file() || device_num(dev_null) == device_num("/") {
        return;
    }

    te.assert_output(
        &["--full-path", "--max-depth", "2", "^/dev/null$", "/"],
        "/dev/null",
    );
    te.assert_output(
        &[
            "--one-file-system",
            "--full-path",
            "--max-depth",
            "2",
            "^/dev/null$",
            "/",
        ],
        "",
    );
}

#[test]
fn test_follow_broken_symlink() {
    let mut te = TestEnv::new(DEFAULT_DIRS, DEFAULT_FILES);
    te.create_broken_symlink("broken_symlink")
        .expect("Failed to create broken symlink.");

    te.assert_output(
        &["symlink"],
        "broken_symlink
        symlink",
    );
    te.assert_output(
        &["--type", "symlink", "symlink"],
        "broken_symlink
        symlink",
    );

    te.assert_output(&["--type", "file", "symlink"], "");

    te.assert_output(
        &["--follow", "--type", "symlink", "symlink"],
        "broken_symlink",
    );
    te.assert_output(&["--follow", "--type", "file", "symlink"], "");
}

/// Null separator (--print0)
#[test]
fn test_print0() {
    let te = TestEnv::new(DEFAULT_DIRS, DEFAULT_FILES);

    te.assert_output(
        &["--print0", "foo"],
        "./a.fooNULL
        ./one/b.fooNULL
        ./one/two/C.Foo2NULL
        ./one/two/c.fooNULL
        ./one/two/three/d.fooNULL
        ./one/two/three/directory_foo/NULL",
    );
}

/// Maximum depth (--max-depth)
#[test]
fn test_max_depth() {
    let te = TestEnv::new(DEFAULT_DIRS, DEFAULT_FILES);

    te.assert_output(
        &["--max-depth", "3"],
        "a.foo
        e1 e2
        one/
        one/b.foo
        one/two/
        one/two/c.foo
        one/two/C.Foo2
        one/two/three/
        symlink",
    );

    te.assert_output(
        &["--max-depth", "2"],
        "a.foo
        e1 e2
        one/
        one/b.foo
        one/two/
        symlink",
    );

    te.assert_output(
        &["--max-depth", "1"],
        "a.foo
        e1 e2
        one/
        symlink",
    );
}

/// Minimum depth (--min-depth)
#[test]
fn test_min_depth() {
    let te = TestEnv::new(DEFAULT_DIRS, DEFAULT_FILES);

    te.assert_output(
        &["--min-depth", "3"],
        "one/two/c.foo
        one/two/C.Foo2
        one/two/three/
        one/two/three/d.foo
        one/two/three/directory_foo/",
    );

    te.assert_output(
        &["--min-depth", "4"],
        "one/two/three/d.foo
        one/two/three/directory_foo/",
    );
}

/// Minimum depth with a broken symlink (regression test for #1017)
///
/// A broken symlink, surfaced while following links, has no depth reported by
/// the walker, so --min-depth used to drop it unconditionally.
#[test]
fn test_min_depth_broken_symlink() {
    let mut te = TestEnv::new(DEFAULT_DIRS, DEFAULT_FILES);
    te.create_broken_symlink("one/two/broken_symlink")
        .expect("Failed to create broken symlink.");

    // The broken symlink sits at depth 3, so it is kept up to that depth.
    te.assert_output(
        &[
            "--follow",
            "--type",
            "symlink",
            "--min-depth",
            "3",
            "broken_symlink",
        ],
        "one/two/broken_symlink",
    );

    // A --min-depth beyond its actual depth must exclude it.
    te.assert_output(
        &[
            "--follow",
            "--type",
            "symlink",
            "--min-depth",
            "4",
            "broken_symlink",
        ],
        "",
    );
}

/// Minimum depth with a broken symlink combined with --absolute-path (#1017)
///
/// With --absolute-path the search root is made absolute before walking, so the
/// broken symlink's depth must still be computed relative to that root rather
/// than from the absolute path's full component count.
#[test]
fn test_min_depth_broken_symlink_absolute_path() {
    let (mut te, abs_path) = get_test_env_with_abs_path(DEFAULT_DIRS, DEFAULT_FILES);
    te.create_broken_symlink("one/two/broken_symlink")
        .expect("Failed to create broken symlink.");

    // The broken symlink sits at depth 3 relative to the (absolute) root.
    te.assert_output(
        &[
            "--follow",
            "--absolute-path",
            "--type",
            "symlink",
            "--min-depth",
            "3",
            "broken_symlink",
        ],
        &format!("{abs_path}/one/two/broken_symlink"),
    );

    // A --min-depth beyond its actual depth must exclude it.
    te.assert_output(
        &[
            "--follow",
            "--absolute-path",
            "--type",
            "symlink",
            "--min-depth",
            "4",
            "broken_symlink",
        ],
        "",
    );
}

/// Minimum depth with a broken symlink under overlapping search roots (#1017)
///
/// When two search roots overlap, the walker visits the same broken symlink once
/// per root, at a different depth each time. Here `one/two/broken_symlink` is at
/// depth 2 under root `one` and at depth 1 under root `one/two`, so --min-depth 2
/// must keep the entry the walker reached via `one` and drop the one it reached
/// via `one/two`. A depth derived from the entry's path cannot distinguish the
/// two visits, since both carry the same path.
#[test]
fn test_min_depth_broken_symlink_overlapping_roots() {
    let mut te = TestEnv::new(DEFAULT_DIRS, DEFAULT_FILES);
    te.create_broken_symlink("one/two/broken_symlink")
        .expect("Failed to create broken symlink.");

    // Only the route through `one` reaches depth 2.
    te.assert_output(
        &[
            "--follow",
            "--type",
            "symlink",
            "--min-depth",
            "2",
            "broken_symlink",
            "one",
            "one/two",
        ],
        "one/two/broken_symlink",
    );

    // Both routes clear --min-depth 1, so it is reported once per root.
    te.assert_output(
        &[
            "--follow",
            "--type",
            "symlink",
            "--min-depth",
            "1",
            "broken_symlink",
            "one",
            "one/two",
        ],
        "one/two/broken_symlink
        one/two/broken_symlink",
    );
}

/// Maximum depth with a broken symlink (#1017)
///
/// A broken symlink must be filtered by --max-depth like any other entry. The
/// default environment also exposes it through the followed `symlink` directory
/// (`symlink -> one/two`), so it is reachable at depth 2 as well as depth 3.
#[test]
fn test_max_depth_broken_symlink() {
    let mut te = TestEnv::new(DEFAULT_DIRS, DEFAULT_FILES);
    te.create_broken_symlink("one/two/broken_symlink")
        .expect("Failed to create broken symlink.");

    // --max-depth 3 keeps both routes to the broken symlink.
    te.assert_output(
        &[
            "--follow",
            "--type",
            "symlink",
            "--max-depth",
            "3",
            "broken_symlink",
        ],
        "one/two/broken_symlink
        symlink/broken_symlink",
    );

    // A --max-depth below either route must exclude it.
    te.assert_output(
        &[
            "--follow",
            "--type",
            "symlink",
            "--max-depth",
            "1",
            "broken_symlink",
        ],
        "",
    );
}

/// Exact depth with a broken symlink (#1017)
///
/// A broken symlink must be kept only at its exact depth. It is reachable at
/// depth 3 (`one/two/broken_symlink`) and, through the followed `symlink`
/// directory, at depth 2 (`symlink/broken_symlink`).
#[test]
fn test_exact_depth_broken_symlink() {
    let mut te = TestEnv::new(DEFAULT_DIRS, DEFAULT_FILES);
    te.create_broken_symlink("one/two/broken_symlink")
        .expect("Failed to create broken symlink.");

    // Only the depth-3 route matches --exact-depth 3.
    te.assert_output(
        &[
            "--follow",
            "--type",
            "symlink",
            "--exact-depth",
            "3",
            "broken_symlink",
        ],
        "one/two/broken_symlink",
    );

    // Only the depth-2 route (via the followed symlink) matches --exact-depth 2,
    // which confirms the depth is computed relative to the search root.
    te.assert_output(
        &[
            "--follow",
            "--type",
            "symlink",
            "--exact-depth",
            "2",
            "broken_symlink",
        ],
        "symlink/broken_symlink",
    );
}

/// Exact depth (--exact-depth)
#[test]
fn test_exact_depth() {
    let te = TestEnv::new(DEFAULT_DIRS, DEFAULT_FILES);

    te.assert_output(
        &["--exact-depth", "3"],
        "one/two/c.foo
        one/two/C.Foo2
        one/two/three/",
    );
}

/// Pruning (--prune)
#[test]
fn test_prune() {
    let dirs = &["foo/bar", "bar/foo", "baz"];
    let files = &[
        "foo/foo.file",
        "foo/bar/foo.file",
        "bar/foo.file",
        "bar/foo/foo.file",
        "baz/foo.file",
    ];

    let te = TestEnv::new(dirs, files);

    te.assert_output(
        &["foo"],
        "foo/
        foo/foo.file
        foo/bar/foo.file
        bar/foo.file
        bar/foo/
        bar/foo/foo.file
        baz/foo.file",
    );

    te.assert_output(
        &["--prune", "foo"],
        "foo/
        bar/foo/
        bar/foo.file
        baz/foo.file",
    );
}

/// Absolute paths (--absolute-path)
#[test]
fn test_absolute_path() {
    let (te, abs_path) = get_test_env_with_abs_path(DEFAULT_DIRS, DEFAULT_FILES);

    te.assert_output(
        &["--absolute-path"],
        &format!(
            "{abs_path}/a.foo
            {abs_path}/e1 e2
            {abs_path}/one/
            {abs_path}/one/b.foo
            {abs_path}/one/two/
            {abs_path}/one/two/c.foo
            {abs_path}/one/two/C.Foo2
            {abs_path}/one/two/three/
            {abs_path}/one/two/three/d.foo
            {abs_path}/one/two/three/directory_foo/
            {abs_path}/symlink",
            abs_path = abs_path
        ),
    );

    te.assert_output(
        &["--absolute-path", "foo"],
        &format!(
            "{abs_path}/a.foo
            {abs_path}/one/b.foo
            {abs_path}/one/two/c.foo
            {abs_path}/one/two/C.Foo2
            {abs_path}/one/two/three/d.foo
            {abs_path}/one/two/three/directory_foo/",
            abs_path = abs_path
        ),
    );
}

/// Show absolute paths if the path argument is absolute
#[test]
fn test_implicit_absolute_path() {
    let (te, abs_path) = get_test_env_with_abs_path(DEFAULT_DIRS, DEFAULT_FILES);

    te.assert_output(
        &["foo", &abs_path],
        &format!(
            "{abs_path}/a.foo
            {abs_path}/one/b.foo
            {abs_path}/one/two/c.foo
            {abs_path}/one/two/C.Foo2
            {abs_path}/one/two/three/d.foo
            {abs_path}/one/two/three/directory_foo/",
            abs_path = abs_path
        ),
    );
}

/// Absolute paths should be normalized
#[test]
fn test_normalized_absolute_path() {
    let (te, abs_path) = get_test_env_with_abs_path(DEFAULT_DIRS, DEFAULT_FILES);

    te.assert_output_subdirectory(
        "one",
        &["--absolute-path", "foo", ".."],
        &format!(
            "{abs_path}/a.foo
            {abs_path}/one/b.foo
            {abs_path}/one/two/c.foo
            {abs_path}/one/two/C.Foo2
            {abs_path}/one/two/three/d.foo
            {abs_path}/one/two/three/directory_foo/",
            abs_path = abs_path
        ),
    );
}

/// File type filter (--type)
#[test]
fn test_type() {
    let te = TestEnv::new(DEFAULT_DIRS, DEFAULT_FILES);

    te.assert_output(
        &["--type", "f"],
        "a.foo
        e1 e2
        one/b.foo
        one/two/c.foo
        one/two/C.Foo2
        one/two/three/d.foo",
    );

    te.assert_output(&["--type", "f", "e1"], "e1 e2");

    te.assert_output(
        &["--type", "d"],
        "one/
        one/two/
        one/two/three/
        one/two/three/directory_foo/",
    );

    te.assert_output(
        &["--type", "d", "--type", "l"],
        "one/
        one/two/
        one/two/three/
        one/two/three/directory_foo/
        symlink",
    );

    te.assert_output(&["--type", "l"], "symlink");
}

/// Test `--type socket`: a UNIX domain socket must be listed when sockets are
/// explicitly requested, and must stay hidden when they are not.
#[cfg(unix)]
#[test]
fn test_type_socket_6ae2dff9() {
    use std::os::unix::net::UnixListener;

    let te = TestEnv::new(&[], &[]);
    let socket_path = te.test_root().join("s_6ae2dff9");

    // Binding creates the socket file on disk; keeping the listener alive keeps the
    // socket in place for the duration of the test.
    let _listener = UnixListener::bind(&socket_path).expect("bind a unix socket");
    assert!(socket_path.exists(), "socket file should exist");

    // `--type socket` requests sockets, so the socket must not be filtered out.
    te.assert_output(&["--type", "socket"], "s_6ae2dff9");
    te.assert_output(&["--type", "s"], "s_6ae2dff9");

    // Control: other (unrequested) types must not list the socket.
    te.assert_output(&["--type", "file"], "");
    te.assert_output(&["--type", "pipe"], "");
}

/// Test `--type executable`
#[cfg(unix)]
#[test]
fn test_type_executable() {
    use std::os::unix::fs::OpenOptionsExt;

    // This test assumes the current user isn't root
    // (otherwise if the executable bit is set for any level, it is executable for the current
    // user)
    if Uid::current().is_root() {
        return;
    }

    let te = TestEnv::new(DEFAULT_DIRS, DEFAULT_FILES);

    fs::OpenOptions::new()
        .create_new(true)
        .truncate(true)
        .write(true)
        .mode(0o777)
        .open(te.test_root().join("executable-file.sh"))
        .unwrap();

    fs::OpenOptions::new()
        .create(true)
        .truncate(true)
        .write(true)
        .mode(0o645)
        .open(te.test_root().join("not-user-executable-file.sh"))
        .unwrap();

    te.assert_output(&["--type", "executable"], "executable-file.sh");

    te.assert_output(
        &["--type", "executable", "--type", "directory"],
        "executable-file.sh
        one/
        one/two/
        one/two/three/
        one/two/three/directory_foo/",
    );
}

/// Test `--type empty`
#[test]
fn test_type_empty() {
    let te = TestEnv::new(&["dir_empty", "dir_nonempty"], &[]);

    create_file_with_size(te.test_root().join("0_bytes.foo"), 0);
    create_file_with_size(te.test_root().join("5_bytes.foo"), 5);

    create_file_with_size(te.test_root().join("dir_nonempty").join("2_bytes.foo"), 2);

    te.assert_output(
        &["--type", "empty"],
        "0_bytes.foo
        dir_empty/",
    );

    te.assert_output(
        &["--type", "empty", "--type", "file", "--type", "directory"],
        "0_bytes.foo
        dir_empty/",
    );

    te.assert_output(&["--type", "empty", "--type", "file"], "0_bytes.foo");

    te.assert_output(&["--type", "empty", "--type", "directory"], "dir_empty/");
}

/// The `executable` type modifier must only constrain the file results it
/// applies to. When another type such as `symlink` is requested in addition,
/// those entries must still be included even if they are not executable.
#[cfg(unix)]
#[test]
fn test_type_executable_combined_with_symlink() {
    use std::os::unix::fs::OpenOptionsExt;

    // This test assumes the current user isn't root
    // (otherwise if the executable bit is set for any level, it is executable for the current
    // user)
    if Uid::current().is_root() {
        return;
    }

    let mut te = TestEnv::new(DEFAULT_DIRS, DEFAULT_FILES);

    fs::OpenOptions::new()
        .create_new(true)
        .truncate(true)
        .write(true)
        .mode(0o777)
        .open(te.test_root().join("executable-file.sh"))
        .unwrap();

    // A broken symlink is a symlink that is not executable.
    te.create_broken_symlink("broken_symlink").unwrap();

    // `--type executable` on its own only lists executable regular files.
    te.assert_output(&["--type", "executable"], "executable-file.sh");

    // Adding `--type symlink` must additionally list *all* symlinks, including
    // the non-executable broken symlink. `symlink` is the pre-existing symlink
    // in the test fixture (pointing at a directory).
    te.assert_output(
        &["--type", "executable", "--type", "symlink"],
        "executable-file.sh
        symlink
        broken_symlink",
    );
}

/// The `empty` type modifier must only constrain the file/directory results it
/// applies to. When another type such as `symlink` is requested in addition,
/// those entries must still be included even if they are not empty.
#[cfg(unix)]
#[test]
fn test_type_empty_combined_with_symlink() {
    let mut te = TestEnv::new(&["dir_empty"], &[]);

    create_file_with_size(te.test_root().join("0_bytes.foo"), 0);
    create_file_with_size(te.test_root().join("5_bytes.foo"), 5);

    // A broken symlink is a symlink that is not considered empty.
    te.create_broken_symlink("broken_symlink").unwrap();

    // `--type empty` on its own only lists empty files and directories.
    te.assert_output(
        &["--type", "empty"],
        "0_bytes.foo
        dir_empty/",
    );

    // Adding `--type symlink` must additionally list *all* symlinks, including
    // the non-empty broken symlink. `symlink` is the symlink from the test
    // fixture (dangling here, as its target does not exist in this environment).
    te.assert_output(
        &["--type", "empty", "--type", "symlink"],
        "0_bytes.foo
        dir_empty/
        broken_symlink
        symlink",
    );
}

/// File extension (--extension)
#[test]
fn test_extension() {
    let te = TestEnv::new(DEFAULT_DIRS, DEFAULT_FILES);

    te.assert_output(
        &["--extension", "foo"],
        "a.foo
        one/b.foo
        one/two/c.foo
        one/two/three/d.foo",
    );

    te.assert_output(
        &["--extension", ".foo"],
        "a.foo
        one/b.foo
        one/two/c.foo
        one/two/three/d.foo",
    );

    te.assert_output(
        &["--extension", ".foo", "--extension", "foo2"],
        "a.foo
        one/b.foo
        one/two/c.foo
        one/two/three/d.foo
        one/two/C.Foo2",
    );

    te.assert_output(&["--extension", ".foo", "a"], "a.foo");

    te.assert_output(&["--extension", "foo2"], "one/two/C.Foo2");

    let te2 = TestEnv::new(&[], &["spam.bar.baz", "egg.bar.baz", "yolk.bar.baz.sig"]);

    te2.assert_output(
        &["--extension", ".bar.baz"],
        "spam.bar.baz
        egg.bar.baz",
    );

    te2.assert_output(&["--extension", "sig"], "yolk.bar.baz.sig");

    te2.assert_output(&["--extension", "bar.baz.sig"], "yolk.bar.baz.sig");

    let te3 = TestEnv::new(&[], &["latin1.e\u{301}xt", "smiley.☻"]);

    te3.assert_output(&["--extension", "☻"], "smiley.☻");

    te3.assert_output(&["--extension", ".e\u{301}xt"], "latin1.e\u{301}xt");

    let te4 = TestEnv::new(&[], &[".hidden", "test.hidden"]);

    te4.assert_output(&["--hidden", "--extension", ".hidden"], "test.hidden");
}

/// No file extension (test for the pattern provided in the --help text)
#[test]
fn test_no_extension() {
    let te = TestEnv::new(
        DEFAULT_DIRS,
        &["a.foo", "aa", "one/b.foo", "one/bb", "one/two/three/d"],
    );

    te.assert_output(
        &["^[^.]+$"],
        "aa
        one/
        one/bb
        one/two/
        one/two/three/
        one/two/three/d
        one/two/three/directory_foo/
        symlink",
    );

    te.assert_output(
        &["^[^.]+$", "--type", "file"],
        "aa
        one/bb
        one/two/three/d",
    );
}

/// Symlink as search directory
#[test]
fn test_symlink_as_root() {
    let mut te = TestEnv::new(DEFAULT_DIRS, DEFAULT_FILES);
    te.create_broken_symlink("broken_symlink")
        .expect("Failed to create broken symlink.");

    // From: http://pubs.opengroup.org/onlinepubs/9699919799/functions/getcwd.html
    // The getcwd() function shall place an absolute pathname of the current working directory in
    // the array pointed to by buf, and return buf. The pathname shall contain no components that
    // are dot or dot-dot, or are symbolic links.
    //
    // Key points:
    // 1. The path of the current working directory of a Unix process cannot contain symlinks.
    // 2. The path of the current working directory of a Windows process can contain symlinks.
    //
    // More:
    // 1. On Windows, symlinks are resolved after the ".." component.
    // 2. On Unix, symlinks are resolved immediately as encountered.

    let parent_parent = if cfg!(windows) { ".." } else { "../.." };
    te.assert_output_subdirectory(
        "symlink",
        &["", parent_parent],
        &format!(
            "{dir}/a.foo
            {dir}/broken_symlink
            {dir}/e1 e2
            {dir}/one/
            {dir}/one/b.foo
            {dir}/one/two/
            {dir}/one/two/c.foo
            {dir}/one/two/C.Foo2
            {dir}/one/two/three/
            {dir}/one/two/three/d.foo
            {dir}/one/two/three/directory_foo/
            {dir}/symlink",
            dir = parent_parent
        ),
    );
}

#[test]
fn test_symlink_and_absolute_path() {
    let (te, abs_path) = get_test_env_with_abs_path(DEFAULT_DIRS, DEFAULT_FILES);

    let expected_path = if cfg!(windows) { "symlink" } else { "one/two" };

    te.assert_output_subdirectory(
        "symlink",
        &["--absolute-path"],
        &format!(
            "{abs_path}/{expected_path}/c.foo
            {abs_path}/{expected_path}/C.Foo2
            {abs_path}/{expected_path}/three/
            {abs_path}/{expected_path}/three/d.foo
            {abs_path}/{expected_path}/three/directory_foo/",
            abs_path = abs_path,
            expected_path = expected_path
        ),
    );
}

#[test]
fn test_symlink_as_absolute_root() {
    let (te, abs_path) = get_test_env_with_abs_path(DEFAULT_DIRS, DEFAULT_FILES);

    te.assert_output(
        &["", &format!("{abs_path}/symlink")],
        &format!(
            "{abs_path}/symlink/c.foo
            {abs_path}/symlink/C.Foo2
            {abs_path}/symlink/three/
            {abs_path}/symlink/three/d.foo
            {abs_path}/symlink/three/directory_foo/",
            abs_path = abs_path
        ),
    );
}

#[test]
fn test_symlink_and_full_path() {
    let (te, abs_path) = get_test_env_with_abs_path(DEFAULT_DIRS, DEFAULT_FILES);
    let root = te.system_root();
    let prefix = escape(&root.to_string_lossy());

    let expected_path = if cfg!(windows) { "symlink" } else { "one/two" };

    te.assert_output_subdirectory(
        "symlink",
        &[
            "--absolute-path",
            "--full-path",
            &format!("^{prefix}.*three"),
        ],
        &format!(
            "{abs_path}/{expected_path}/three/
            {abs_path}/{expected_path}/three/d.foo
            {abs_path}/{expected_path}/three/directory_foo/",
            abs_path = abs_path,
            expected_path = expected_path
        ),
    );
}

#[test]
fn test_symlink_and_full_path_abs_path() {
    let (te, abs_path) = get_test_env_with_abs_path(DEFAULT_DIRS, DEFAULT_FILES);
    let root = te.system_root();
    let prefix = escape(&root.to_string_lossy());
    te.assert_output(
        &[
            "--full-path",
            &format!("^{prefix}.*symlink.*three"),
            &format!("{abs_path}/symlink"),
        ],
        &format!(
            "{abs_path}/symlink/three/
            {abs_path}/symlink/three/d.foo
            {abs_path}/symlink/three/directory_foo/",
            abs_path = abs_path
        ),
    );
}
/// Exclude patterns (--exclude)
#[test]
fn test_excludes() {
    let te = TestEnv::new(DEFAULT_DIRS, DEFAULT_FILES);

    te.assert_output(
        &["--exclude", "*.foo"],
        "one/
        one/two/
        one/two/C.Foo2
        one/two/three/
        one/two/three/directory_foo/
        e1 e2
        symlink",
    );

    te.assert_output(
        &["--exclude", "*.foo", "--exclude", "*.Foo2"],
        "one/
        one/two/
        one/two/three/
        one/two/three/directory_foo/
        e1 e2
        symlink",
    );

    te.assert_output(
        &["--exclude", "*.foo", "--exclude", "*.Foo2", "foo"],
        "one/two/three/directory_foo/",
    );

    te.assert_output(
        &["--exclude", "one/two/", "foo"],
        "a.foo
        one/b.foo",
    );

    te.assert_output(
        &["--exclude", "one/**/*.foo"],
        "a.foo
        e1 e2
        one/
        one/two/
        one/two/C.Foo2
        one/two/three/
        one/two/three/directory_foo/
        symlink",
    );
}

#[test]
fn format() {
    let te = TestEnv::new(DEFAULT_DIRS, DEFAULT_FILES);

    te.assert_output(
        &["--format", "path={}", "--path-separator=/"],
        "path=a.foo
        path=e1 e2
        path=one
        path=one/b.foo
        path=one/two
        path=one/two/C.Foo2
        path=one/two/c.foo
        path=one/two/three
        path=one/two/three/d.foo
        path=one/two/three/directory_foo
        path=symlink",
    );

    te.assert_output(
        &["foo", "--format", "noExt={.}", "--path-separator=/"],
        "noExt=a
        noExt=one/b
        noExt=one/two/C
        noExt=one/two/c
        noExt=one/two/three/d
        noExt=one/two/three/directory_foo",
    );

    te.assert_output(
        &["foo", "--format", "basename={/}", "--path-separator=/"],
        "basename=a.foo
        basename=b.foo
        basename=C.Foo2
        basename=c.foo
        basename=d.foo
        basename=directory_foo",
    );

    te.assert_output(
        &["foo", "--format", "name={/.}", "--path-separator=/"],
        "name=a
        name=b
        name=C
        name=c
        name=d
        name=directory_foo",
    );

    te.assert_output(
        &["foo", "--format", "parent={//}", "--path-separator=/"],
        "parent=.
        parent=one
        parent=one/two
        parent=one/two
        parent=one/two/three
        parent=one/two/three",
    );

    // Templates may start with '-' (e.g. markdown list items); see #2126.
    te.assert_output(
        &["foo", "--format", "- {/.}", "--path-separator=/"],
        "- a
        - b
        - C
        - c
        - d
        - directory_foo",
    );
}

/// Shell script execution (--exec)
#[test]
fn test_exec() {
    let (te, abs_path) = get_test_env_with_abs_path(DEFAULT_DIRS, DEFAULT_FILES);
    // TODO Windows tests: D:file.txt \file.txt \\server\share\file.txt ...
    if !cfg!(windows) {
        te.assert_output(
            &["--absolute-path", "foo", "--exec", "echo"],
            &format!(
                "{abs_path}/a.foo
                {abs_path}/one/b.foo
                {abs_path}/one/two/C.Foo2
                {abs_path}/one/two/c.foo
                {abs_path}/one/two/three/d.foo
                {abs_path}/one/two/three/directory_foo",
                abs_path = abs_path
            ),
        );

        te.assert_output(
            &["foo", "--exec", "echo", "{}"],
            "./a.foo
            ./one/b.foo
            ./one/two/C.Foo2
            ./one/two/c.foo
            ./one/two/three/d.foo
            ./one/two/three/directory_foo",
        );

        te.assert_output(
            &["foo", "--strip-cwd-prefix", "--exec", "echo", "{}"],
            "a.foo
            one/b.foo
            one/two/C.Foo2
            one/two/c.foo
            one/two/three/d.foo
            one/two/three/directory_foo",
        );

        te.assert_output(
            &["foo", "--exec", "echo", "{.}"],
            "a
            one/b
            one/two/C
            one/two/c
            one/two/three/d
            one/two/three/directory_foo",
        );

        te.assert_output(
            &["foo", "--exec", "echo", "{/}"],
            "a.foo
            b.foo
            C.Foo2
            c.foo
            d.foo
            directory_foo",
        );

        te.assert_output(
            &["foo", "--exec", "echo", "{/.}"],
            "a
            b
            C
            c
            d
            directory_foo",
        );

        te.assert_output(
            &["foo", "--exec", "echo", "{//}"],
            ".
            ./one
            ./one/two
            ./one/two
            ./one/two/three
            ./one/two/three",
        );

        te.assert_output(&["e1", "--exec", "printf", "%s.%s\n"], "./e1 e2.");
    }
}

#[cfg(unix)]
#[test]
fn test_exec_no_extension_placeholder_keeps_dash_prefix() {
    let te = TestEnv::new(&[], &["-rf.jpg"]);

    te.assert_output(
        &["--extension", "jpg", "--exec", "printf", "[%s]\\n", "{.}"],
        "[./-rf]",
    );
}

// TODO test for windows
#[cfg(not(windows))]
#[test]
fn test_exec_multi() {
    let (te, abs_path) = get_test_env_with_abs_path(DEFAULT_DIRS, DEFAULT_FILES);

    te.assert_output(
        &[
            "--absolute-path",
            "foo",
            "--exec",
            "echo",
            ";",
            "--exec",
            "echo",
            "test",
            "{/}",
        ],
        &format!(
            "{abs_path}/a.foo
                {abs_path}/one/b.foo
                {abs_path}/one/two/C.Foo2
                {abs_path}/one/two/c.foo
                {abs_path}/one/two/three/d.foo
                {abs_path}/one/two/three/directory_foo
                test a.foo
                test b.foo
                test C.Foo2
                test c.foo
                test d.foo
                test directory_foo",
            abs_path = abs_path
        ),
    );

    te.assert_output(
        &[
            "e1", "--exec", "echo", "{.}", ";", "--exec", "echo", "{/}", ";", "--exec", "echo",
            "{//}", ";", "--exec", "echo", "{/.}",
        ],
        "e1 e2
        e1 e2
        .
        e1 e2",
    );

    // We use printf here because we need to suppress a newline and
    // echo -n is not POSIX-compliant.
    te.assert_output(
        &[
            "foo", "--exec", "printf", "%s", "{/}: ", ";", "--exec", "printf", "%s\\n", "{//}",
        ],
        "a.foo: .
        b.foo: ./one
        C.Foo2: ./one/two
        c.foo: ./one/two
        d.foo: ./one/two/three
        directory_foo: ./one/two/three",
    );
}

#[cfg(not(windows))]
#[test]
fn test_exec_nulls() {
    let te = TestEnv::new(DEFAULT_DIRS, DEFAULT_FILES);
    te.assert_output(
        &["foo", "--print0", "--exec", "printf", "p=%s"],
        "p=./a.fooNULL
        p=./one/b.fooNULL
        p=./one/two/C.Foo2NULL
        p=./one/two/c.fooNULL
        p=./one/two/three/d.fooNULL
        p=./one/two/three/directory_fooNULL",
    );
}

#[test]
fn test_exec_batch() {
    let (te, abs_path) = get_test_env_with_abs_path(DEFAULT_DIRS, DEFAULT_FILES);
    let te = te.normalize_line(true);

    // TODO Test for windows
    if !cfg!(windows) {
        te.assert_output(
            &["--absolute-path", "foo", "--exec-batch", "echo"],
            &format!(
                "{abs_path}/a.foo {abs_path}/one/b.foo {abs_path}/one/two/C.Foo2 {abs_path}/one/two/c.foo {abs_path}/one/two/three/d.foo {abs_path}/one/two/three/directory_foo",
                abs_path = abs_path
            ),
        );

        te.assert_output(
            &["foo", "--exec-batch", "echo", "{}"],
            "./a.foo ./one/b.foo ./one/two/C.Foo2 ./one/two/c.foo ./one/two/three/d.foo ./one/two/three/directory_foo",
        );

        te.assert_output(
            &["foo", "--strip-cwd-prefix", "--exec-batch", "echo", "{}"],
            "a.foo one/b.foo one/two/C.Foo2 one/two/c.foo one/two/three/d.foo one/two/three/directory_foo",
        );

        te.assert_output(
            &["foo", "--exec-batch", "echo", "{/}"],
            "a.foo b.foo C.Foo2 c.foo d.foo directory_foo",
        );

        te.assert_output(
            &["no_match", "--exec-batch", "echo", "Matched: ", "{/}"],
            "",
        );

        te.assert_failure_with_error(
            &["foo", "--exec-batch", "echo", "{}", "{}"],
            "error: Only one placeholder allowed for batch commands\n\
            \n\
            Usage: fd [OPTIONS] [pattern] [path]...\n\
            \n\
            For more information, try '--help'.\n\
            ",
        );

        te.assert_failure_with_error(
            &["foo", "--exec-batch", "echo", "{/}", ";", "-x", "echo"],
            "error: the argument '--exec-batch <cmd>...' cannot be used with '--exec <cmd>...'\n\
            \n\
            Usage: fd --exec-batch <cmd>... <pattern> [path]...\n\
            \n\
            For more information, try '--help'.\n\
            ",
        );

        te.assert_failure_with_error(
            &["foo", "--exec-batch"],
            "error: a value is required for '--exec-batch <cmd>...' but none was supplied\n\
            \n\
            For more information, try '--help'.\n\
            ",
        );

        te.assert_failure_with_error(
            &["foo", "--exec-batch", "echo {}"],
            "error: First argument of --exec-batch must be a fixed executable, not a placeholder\n\
            \n\
            Usage: fd [OPTIONS] [pattern] [path]...\n\
            \n\
            For more information, try '--help'.\n\
            ",
        );

        te.assert_failure_with_error(&["a.foo", "--exec-batch", "bash", "-c", "exit 1"], "");
    }
}

#[test]
fn test_exec_batch_multi() {
    // TODO test for windows
    if cfg!(windows) {
        return;
    }
    let te = TestEnv::new(DEFAULT_DIRS, DEFAULT_FILES);

    let output = te.assert_success_and_get_output(
        ".",
        &[
            "foo",
            "--exec-batch",
            "echo",
            "{}",
            ";",
            "--exec-batch",
            "echo",
            "{/}",
        ],
    );
    let stdout = std::str::from_utf8(&output.stdout).unwrap();
    let lines: Vec<_> = stdout
        .lines()
        .map(|l| {
            let mut words: Vec<_> = l.split_whitespace().collect();
            words.sort_unstable();
            words
        })
        .collect();

    assert_eq!(
        lines,
        &[
            [
                "./a.foo",
                "./one/b.foo",
                "./one/two/C.Foo2",
                "./one/two/c.foo",
                "./one/two/three/d.foo",
                "./one/two/three/directory_foo"
            ],
            [
                "C.Foo2",
                "a.foo",
                "b.foo",
                "c.foo",
                "d.foo",
                "directory_foo"
            ],
        ]
    );

    te.assert_failure_with_error(
        &[
            "a.foo",
            "--exec-batch",
            "echo",
            ";",
            "--exec-batch",
            "bash",
            "-c",
            "exit 1",
        ],
        "",
    );
}

#[test]
fn test_exec_batch_with_limit() {
    // TODO Test for windows
    if cfg!(windows) {
        return;
    }

    let te = TestEnv::new(DEFAULT_DIRS, DEFAULT_FILES);

    let output = te.assert_success_and_get_output(
        ".",
        &["foo", "--batch-size=2", "--exec-batch", "echo", "{}"],
    );
    let stdout = String::from_utf8_lossy(&output.stdout);

    for line in stdout.lines() {
        assert_eq!(2, line.split_whitespace().count());
    }

    let mut paths: Vec<_> = stdout
        .lines()
        .flat_map(|line| line.split_whitespace())
        .collect();
    paths.sort_unstable();
    assert_eq!(
        &paths,
        &[
            "./a.foo",
            "./one/b.foo",
            "./one/two/C.Foo2",
            "./one/two/c.foo",
            "./one/two/three/d.foo",
            "./one/two/three/directory_foo"
        ],
    );
}

/// Shell script execution (--exec) with a custom --path-separator
#[test]
fn test_exec_with_separator() {
    // On Windows, `echo` is only a shell builtin unless an `echo` executable is installed.
    if cfg!(windows) && std::process::Command::new("echo").output().is_err() {
        return;
    }

    let (te, abs_path) = get_test_env_with_abs_path(DEFAULT_DIRS, DEFAULT_FILES);
    te.assert_output(
        &[
            "--path-separator=#",
            "--absolute-path",
            "foo",
            "--exec",
            "echo",
        ],
        &format!(
            "{abs_path}#a.foo
                {abs_path}#one#b.foo
                {abs_path}#one#two#C.Foo2
                {abs_path}#one#two#c.foo
                {abs_path}#one#two#three#d.foo
                {abs_path}#one#two#three#directory_foo",
            abs_path = abs_path.replace(std::path::MAIN_SEPARATOR, "#"),
        ),
    );

    te.assert_output(
        &["--path-separator=#", "foo", "--exec", "echo", "{}"],
        ".#a.foo
            .#one#b.foo
            .#one#two#C.Foo2
            .#one#two#c.foo
            .#one#two#three#d.foo
            .#one#two#three#directory_foo",
    );

    te.assert_output(
        &["--path-separator=#", "foo", "--exec", "echo", "{.}"],
        "a
            one#b
            one#two#C
            one#two#c
            one#two#three#d
            one#two#three#directory_foo",
    );

    te.assert_output(
        &["--path-separator=#", "foo", "--exec", "echo", "{/}"],
        "a.foo
            b.foo
            C.Foo2
            c.foo
            d.foo
            directory_foo",
    );

    te.assert_output(
        &["--path-separator=#", "foo", "--exec", "echo", "{/.}"],
        "a
            b
            C
            c
            d
            directory_foo",
    );

    te.assert_output(
        &["--path-separator=#", "foo", "--exec", "echo", "{//}"],
        ".
            .#one
            .#one#two
            .#one#two
            .#one#two#three
            .#one#two#three",
    );

    te.assert_output(
        &["--path-separator=#", "e1", "--exec", "printf", "%s.%s\n"],
        ".#e1 e2.",
    );
}

/// Non-zero exit code (--quiet)
#[test]
fn test_quiet() {
    let dirs = &[];
    let files = &["a.foo", "b.foo"];
    let te = TestEnv::new(dirs, files);

    te.assert_output(&["-q"], "");
    te.assert_output(&["--quiet"], "");
    te.assert_output(&["--has-results"], "");
    te.assert_failure_with_error(&["--quiet", "c.foo"], "")
}

/// Literal search (--fixed-strings)
#[test]
fn test_fixed_strings() {
    let dirs = &["test1", "test2"];
    let files = &["test1/a.foo", "test1/a_foo", "test2/Download (1).tar.gz"];
    let te = TestEnv::new(dirs, files);

    // Regex search, dot is treated as "any character"
    te.assert_output(
        &["a.foo"],
        "test1/a.foo
         test1/a_foo",
    );

    // Literal search, dot is treated as character
    te.assert_output(&["--fixed-strings", "a.foo"], "test1/a.foo");

    // Regex search, parens are treated as group
    te.assert_output(&["download (1)"], "");

    // Literal search, parens are treated as characters. Case-insensitive by default.
    te.assert_output(
        &["--fixed-strings", "download (1)"],
        "test2/Download (1).tar.gz",
    );

    // Combine with --case-sensitive (unmatched).
    te.assert_output(&["--fixed-strings", "--case-sensitive", "download (1)"], "");

    // Combine with --case-sensitive (matched).
    te.assert_output(
        &["--fixed-strings", "--case-sensitive", "Download (1)"],
        "test2/Download (1).tar.gz",
    );
}

/// Literal search, non-substring (--exact)
#[test]
fn test_exact_literal_nonsubstring() {
    let dirs = &["test1", "test2"];
    let files = &[
        "test1/a.foo",
        "test1/aa.foo",
        "test1/a.food",
        "test1/ca.food",
        "test1/a_foo",
        "test2/Download (1).tar.gz",
    ];
    let te = TestEnv::new(dirs, files);

    // Literal search, dot is treated as character. Should match only the exact name,
    // not "aa.foo", "a.food", or "ca.food".
    te.assert_output(&["--exact", "a.foo"], "test1/a.foo");

    // Literal search, parens are treated as characters. Substring should not match.
    te.assert_output(&["--exact", "download (1)"], "");

    // Literal search, parens are treated as characters. Case-insensitive by default.
    te.assert_output(
        &["--exact", "download (1).tar.gz"],
        "test2/Download (1).tar.gz",
    );

    // Combine with --case-sensitive, should not match due to case mismatch.
    te.assert_output(&["--exact", "--case-sensitive", "download (1).tar.gz"], "");

    // Combine with --case-sensitive, exact match should match.
    te.assert_output(
        &["--exact", "--case-sensitive", "Download (1).tar.gz"],
        "test2/Download (1).tar.gz",
    );
}

/// Filenames with invalid UTF-8 sequences
#[cfg(target_os = "linux")]
#[test]
fn test_invalid_utf8() {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;

    let dirs = &["test1"];
    let files = &[];
    let te = TestEnv::new(dirs, files);

    fs::File::create(
        te.test_root()
            .join(OsStr::from_bytes(b"test1/test_\xFEinvalid.txt")),
    )
    .unwrap();

    te.assert_output(&["", "test1/"], "test1/test_�invalid.txt");

    te.assert_output(&["invalid", "test1/"], "test1/test_�invalid.txt");

    // Should not be found under a different extension
    te.assert_output(&["-e", "zip", "", "test1/"], "");
}

/// Filtering for file size (--size)
#[test]
fn test_size() {
    let te = TestEnv::new(&[], &[]);

    create_file_with_size(te.test_root().join("0_bytes.foo"), 0);
    create_file_with_size(te.test_root().join("11_bytes.foo"), 11);
    create_file_with_size(te.test_root().join("30_bytes.foo"), 30);
    create_file_with_size(te.test_root().join("3_kilobytes.foo"), 3 * 1000);
    create_file_with_size(te.test_root().join("4_kibibytes.foo"), 4 * 1024);

    // Zero and non-zero sized files.
    te.assert_output(
        &["", "--size", "+0B"],
        "0_bytes.foo
        11_bytes.foo
        30_bytes.foo
        3_kilobytes.foo
        4_kibibytes.foo",
    );

    // Zero sized files.
    te.assert_output(&["", "--size", "-0B"], "0_bytes.foo");
    te.assert_output(&["", "--size", "0B"], "0_bytes.foo");
    te.assert_output(&["", "--size=0B"], "0_bytes.foo");
    te.assert_output(&["", "-S", "0B"], "0_bytes.foo");

    // Files with 2 bytes or more.
    te.assert_output(
        &["", "--size", "+2B"],
        "11_bytes.foo
        30_bytes.foo
        3_kilobytes.foo
        4_kibibytes.foo",
    );

    // Files with 2 bytes or less.
    te.assert_output(&["", "--size", "-2B"], "0_bytes.foo");

    // Files with size between 1 byte and 11 bytes.
    te.assert_output(&["", "--size", "+1B", "--size", "-11B"], "11_bytes.foo");

    // Files with size equal 11 bytes.
    te.assert_output(&["", "--size", "11B"], "11_bytes.foo");

    // Files with size between 1 byte and 30 bytes.
    te.assert_output(
        &["", "--size", "+1B", "--size", "-30B"],
        "11_bytes.foo
        30_bytes.foo",
    );

    // Combine with a search pattern
    te.assert_output(&["^11_", "--size", "+1B", "--size", "-30B"], "11_bytes.foo");

    // Files with size between 12 and 30 bytes.
    te.assert_output(&["", "--size", "+12B", "--size", "-30B"], "30_bytes.foo");

    // Files with size between 31 and 100 bytes.
    te.assert_output(&["", "--size", "+31B", "--size", "-100B"], "");

    // Files with size between 3 kibibytes and 5 kibibytes.
    te.assert_output(&["", "--size", "+3ki", "--size", "-5ki"], "4_kibibytes.foo");

    // Files with size between 3 kilobytes and 5 kilobytes.
    te.assert_output(
        &["", "--size", "+3k", "--size", "-5k"],
        "3_kilobytes.foo
        4_kibibytes.foo",
    );

    // Files with size greater than 3 kilobytes and less than 3 kibibytes.
    te.assert_output(&["", "--size", "+3k", "--size", "-3ki"], "3_kilobytes.foo");

    // Files with size equal 4 kibibytes.
    te.assert_output(&["", "--size", "+4ki", "--size", "-4ki"], "4_kibibytes.foo");
    te.assert_output(&["", "--size", "4ki"], "4_kibibytes.foo");
}

#[cfg(test)]
fn create_file_with_modified<P: AsRef<Path>>(path: P, duration_in_secs: u64) {
    let st = SystemTime::now() - Duration::from_secs(duration_in_secs);
    let ft = filetime::FileTime::from_system_time(st);
    fs::File::create(&path).expect("creation failed");
    filetime::set_file_times(&path, ft, ft).expect("time modification failed");
}

#[cfg(test)]
fn remove_symlink<P: AsRef<Path>>(path: P) {
    #[cfg(unix)]
    fs::remove_file(path).expect("remove symlink");

    // On Windows, symlinks remember whether they point to files or directories, so try both
    #[cfg(windows)]
    fs::remove_file(path.as_ref())
        .or_else(|_| fs::remove_dir(path.as_ref()))
        .expect("remove symlink");
}

#[test]
fn test_modified_relative() {
    let te = TestEnv::new(&[], &[]);
    remove_symlink(te.test_root().join("symlink"));
    create_file_with_modified(te.test_root().join("foo_0_now"), 0);
    create_file_with_modified(te.test_root().join("bar_1_min"), 60);
    create_file_with_modified(te.test_root().join("foo_10_min"), 600);
    create_file_with_modified(te.test_root().join("bar_1_h"), 60 * 60);
    create_file_with_modified(te.test_root().join("foo_2_h"), 2 * 60 * 60);
    create_file_with_modified(te.test_root().join("bar_1_day"), 24 * 60 * 60);

    te.assert_output(
        &["", "--changed-within", "15min"],
        "foo_0_now
        bar_1_min
        foo_10_min",
    );

    te.assert_output(
        &["", "--change-older-than", "15min"],
        "bar_1_h
        foo_2_h
        bar_1_day",
    );

    te.assert_output(
        &["foo", "--changed-within", "12h"],
        "foo_0_now
        foo_10_min
        foo_2_h",
    );
}

#[cfg(test)]
fn change_file_modified<P: AsRef<Path>>(path: P, iso_date: &str) {
    let st = iso_date
        .parse::<Timestamp>()
        .and_then(SystemTime::try_from)
        .expect("invalid date");
    let ft = filetime::FileTime::from_system_time(st);
    filetime::set_file_times(path, ft, ft).expect("time modification failde");
}

#[test]
fn test_modified_absolute() {
    let te = TestEnv::new(&[], &["15mar2018", "30dec2017"]);
    remove_symlink(te.test_root().join("symlink"));
    change_file_modified(te.test_root().join("15mar2018"), "2018-03-15T12:00:00Z");
    change_file_modified(te.test_root().join("30dec2017"), "2017-12-30T23:59:00Z");

    te.assert_output(
        &["", "--change-newer-than", "2018-01-01 00:00:00"],
        "15mar2018",
    );
    te.assert_output(
        &["", "--changed-before", "2018-01-01 00:00:00"],
        "30dec2017",
    );
}

#[cfg(unix)]
#[test]
fn test_owner_ignore_all() {
    let te = TestEnv::new(DEFAULT_DIRS, DEFAULT_FILES);
    te.assert_output(&["--owner", ":", "a.foo"], "a.foo");
    te.assert_output(&["--owner", "", "a.foo"], "a.foo");
}

#[cfg(unix)]
#[test]
fn test_owner_current_user() {
    let te = TestEnv::new(DEFAULT_DIRS, DEFAULT_FILES);
    let uid = Uid::current();
    te.assert_output(&["--owner", &uid.to_string(), "a.foo"], "a.foo");
    if let Ok(Some(user)) = User::from_uid(uid) {
        te.assert_output(&["--owner", &user.name, "a.foo"], "a.foo");
    }
}

#[cfg(unix)]
#[test]
fn test_owner_current_group() {
    let te = TestEnv::new(DEFAULT_DIRS, DEFAULT_FILES);
    let gid = Gid::current();
    te.assert_output(&["--owner", &format!(":{gid}"), "a.foo"], "a.foo");
    if let Ok(Some(group)) = Group::from_gid(gid) {
        te.assert_output(&["--owner", &format!(":{}", group.name), "a.foo"], "a.foo");
    }
}

#[cfg(target_os = "linux")]
#[test]
fn test_owner_root() {
    // This test assumes the current user isn't root
    if Uid::current().is_root() || Gid::current() == Gid::from_raw(0) {
        return;
    }
    let te = TestEnv::new(DEFAULT_DIRS, DEFAULT_FILES);
    te.assert_output(&["--owner", "root", "a.foo"], "");
    te.assert_output(&["--owner", "0", "a.foo"], "");
    te.assert_output(&["--owner", ":root", "a.foo"], "");
    te.assert_output(&["--owner", ":0", "a.foo"], "");
}

#[test]
fn test_custom_path_separator() {
    let te = TestEnv::new(DEFAULT_DIRS, DEFAULT_FILES);

    te.assert_output(
        &["foo", "one", "--path-separator", "="],
        "one=b.foo
        one=two=c.foo
        one=two=C.Foo2
        one=two=three=d.foo
        one=two=three=directory_foo=",
    );

    te.assert_output(
        &["foo", "./one", "--path-separator", "="],
        ".=one=b.foo
        .=one=two=c.foo
        .=one=two=C.Foo2
        .=one=two=three=d.foo
        .=one=two=three=directory_foo=",
    );
}

#[cfg(windows)]
#[test]
fn test_windows_explicit_current_dir_separator_consistency() {
    let te = TestEnv::new(DEFAULT_DIRS, DEFAULT_FILES);

    // Native Windows (cmd / PowerShell): MSYSTEM is unset, output uses native '\'
    for search_path in [".", r".\"] {
        let output = std::process::Command::new(te.test_exe())
            .current_dir(te.test_root())
            .env_remove("MSYSTEM")
            .args(["b.foo", search_path])
            .output()
            .unwrap();
        assert!(output.status.success());
        let stdout = String::from_utf8(output.stdout).unwrap();
        assert_eq!(stdout.trim(), r".\one\b.foo");
    }

    // MSYS / Git Bash: MSYSTEM is set, output uses '/'
    for search_path in [".", "./"] {
        let output = std::process::Command::new(te.test_exe())
            .current_dir(te.test_root())
            .env("MSYSTEM", "MINGW64")
            .args(["b.foo", search_path])
            .output()
            .unwrap();
        assert!(output.status.success());
        let stdout = String::from_utf8(output.stdout).unwrap();
        assert_eq!(stdout.trim(), "./one/b.foo");
    }
}

#[test]
fn test_base_directory() {
    let te = TestEnv::new(DEFAULT_DIRS, DEFAULT_FILES);

    te.assert_output(
        &["--base-directory", "one"],
        "b.foo
        two/
        two/c.foo
        two/C.Foo2
        two/three/
        two/three/d.foo
        two/three/directory_foo/",
    );

    te.assert_output(
        &["--base-directory", "one/two/", "foo"],
        "c.foo
        C.Foo2
        three/d.foo
        three/directory_foo/",
    );

    // Explicit root path
    te.assert_output(
        &["--base-directory", "one", "foo", "two"],
        "two/c.foo
        two/C.Foo2
        two/three/d.foo
        two/three/directory_foo/",
    );

    // Ignore base directory when absolute path is used
    let (te, abs_path) = get_test_env_with_abs_path(DEFAULT_DIRS, DEFAULT_FILES);
    let abs_base_dir = &format!("{abs_path}/one/two/", abs_path = abs_path);
    te.assert_output(
        &["--base-directory", abs_base_dir, "foo", &abs_path],
        &format!(
            "{abs_path}/a.foo
            {abs_path}/one/b.foo
            {abs_path}/one/two/c.foo
            {abs_path}/one/two/C.Foo2
            {abs_path}/one/two/three/d.foo
            {abs_path}/one/two/three/directory_foo/",
            abs_path = abs_path
        ),
    );
}

#[test]
fn test_max_results() {
    let te = TestEnv::new(DEFAULT_DIRS, DEFAULT_FILES);

    // Unrestricted
    te.assert_output(
        &["--max-results=0", "c.foo"],
        "one/two/C.Foo2
         one/two/c.foo",
    );

    // Limited to two results
    te.assert_output(
        &["--max-results=2", "c.foo"],
        "one/two/C.Foo2
         one/two/c.foo",
    );

    // Limited to one result. We could find either C.Foo2 or c.foo
    let assert_just_one_result_with_option = |option| {
        let output = te.assert_success_and_get_output(".", &[option, "c.foo"]);
        let stdout = String::from_utf8_lossy(&output.stdout)
            .trim()
            .replace(&std::path::MAIN_SEPARATOR.to_string(), "/");
        assert!(stdout == "one/two/C.Foo2" || stdout == "one/two/c.foo");
    };
    assert_just_one_result_with_option("--max-results=1");
    assert_just_one_result_with_option("-1");

    // check that --max-results & -1 conflict with --exec
    te.assert_failure(&["thing", "--max-results=0", "--exec=cat"]);
    te.assert_failure(&["thing", "-1", "--exec=cat"]);
    te.assert_failure(&["thing", "--max-results=1", "-1", "--exec=cat"]);
}

/// Filenames with non-utf8 paths are passed to the executed program unchanged
///
/// Note:
/// - the test is disabled on Darwin/OSX, since it coerces file names to UTF-8,
///   even when the requested file name is not valid UTF-8.
/// - the test is currently disabled on Windows because I'm not sure how to create
///   invalid UTF-8 files on Windows
#[cfg(all(unix, not(target_os = "macos")))]
#[test]
fn test_exec_invalid_utf8() {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;

    let dirs = &["test1"];
    let files = &[];
    let te = TestEnv::new(dirs, files);

    fs::File::create(
        te.test_root()
            .join(OsStr::from_bytes(b"test1/test_\xFEinvalid.txt")),
    )
    .unwrap();

    te.assert_output_raw(
        &["", "test1/", "--exec", "echo", "{}"],
        b"test1/test_\xFEinvalid.txt\n",
    );

    te.assert_output_raw(
        &["", "test1/", "--exec", "echo", "{/}"],
        b"test_\xFEinvalid.txt\n",
    );

    te.assert_output_raw(&["", "test1/", "--exec", "echo", "{//}"], b"test1\n");

    te.assert_output_raw(
        &["", "test1/", "--exec", "echo", "{.}"],
        b"test1/test_\xFEinvalid\n",
    );

    te.assert_output_raw(
        &["", "test1/", "--exec", "echo", "{/.}"],
        b"test_\xFEinvalid\n",
    );
}

/// --format with non-utf8 paths writes the raw bytes when the output is piped
///
/// Note:
/// - the test is disabled on Darwin/OSX, since it coerces file names to UTF-8,
///   even when the requested file name is not valid UTF-8.
/// - the test is currently disabled on Windows because I'm not sure how to create
///   invalid UTF-8 files on Windows
#[cfg(all(unix, not(target_os = "macos")))]
#[test]
fn test_format_invalid_utf8() {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;

    let dirs = &["test1"];
    let files = &[];
    let te = TestEnv::new(dirs, files);

    fs::File::create(
        te.test_root()
            .join(OsStr::from_bytes(b"test1/test_\xFEinvalid.txt")),
    )
    .unwrap();

    te.assert_output_raw(
        &["", "test1/", "--format", "{}"],
        b"test1/test_\xFEinvalid.txt\n",
    );

    te.assert_output_raw(
        &["", "test1/", "--format", "{/}"],
        b"test_\xFEinvalid.txt\n",
    );

    te.assert_output_raw(&["", "test1/", "--format", "{//}"], b"test1\n");

    te.assert_output_raw(
        &["", "test1/", "--format", "{.}"],
        b"test1/test_\xFEinvalid\n",
    );

    te.assert_output_raw(&["", "test1/", "--format", "{/.}"], b"test_\xFEinvalid\n");

    te.assert_output_raw(
        &["", "test1/", "--format", "{}", "--print0"],
        b"test1/test_\xFEinvalid.txt\0",
    );

    // Test with custom path separator
    te.assert_output_raw(
        &["", "test1/", "--format", "{}", "--path-separator", "="],
        b"test1=test_\xFEinvalid.txt\n",
    );
}

#[test]
fn test_list_details() {
    let te = TestEnv::new(DEFAULT_DIRS, DEFAULT_FILES);

    // On Windows, 'fd --list-details' needs GNU 'ls'.
    if cfg!(windows)
        && std::process::Command::new("ls")
            .arg("--version")
            .output()
            .is_err()
    {
        te.assert_failure_with_error(
            &["--list-details"],
            "[fd error]: 'fd --list-details' is not supported on Windows unless GNU 'ls' is installed.",
        );
        return;
    }

    // Make sure we can execute 'fd --list-details' without any errors.
    te.assert_success_and_get_output(".", &["--list-details"]);
}

#[test]
fn test_single_and_multithreaded_execution() {
    let te = TestEnv::new(DEFAULT_DIRS, DEFAULT_FILES);

    te.assert_output(&["--threads=1", "a.foo"], "a.foo");
    te.assert_output(&["--threads=16", "a.foo"], "a.foo");
}

/// Make sure that fd fails if numeric arguments can not be parsed
#[test]
fn test_number_parsing_errors() {
    let te = TestEnv::new(&[], &[]);

    te.assert_failure(&["--threads=a"]);
    te.assert_failure(&["-j", ""]);
    te.assert_failure(&["--threads=0"]);
    te.assert_failure_with_error(
        &["--threads=1025"],
        "error: invalid value '1025' for '--threads <num>': must not be greater than 1024",
    );
    // Large but syntactically valid values used to overflow the results-channel
    // capacity (or exhaust the thread-spawn limit) and abort instead of
    // returning a normal usage error, see #2078.
    te.assert_failure_with_error(
        &["--threads=99999999"],
        "error: invalid value '99999999' for '--threads <num>': must not be greater than 1024",
    );

    te.assert_failure(&["--min-depth=a"]);
    te.assert_failure(&["--mindepth=a"]);
    te.assert_failure(&["--max-depth=a"]);
    te.assert_failure(&["--maxdepth=a"]);
    te.assert_failure(&["--exact-depth=a"]);

    te.assert_failure(&["--max-buffer-time=a"]);

    te.assert_failure(&["--max-results=a"]);
}

#[test_case("--hidden", &["--no-hidden"] ; "hidden")]
#[test_case("--no-ignore", &["--ignore"] ; "no-ignore")]
#[test_case("--no-ignore-vcs", &["--ignore-vcs"] ; "no-ignore-vcs")]
#[test_case("--no-require-git", &["--require-git"] ; "no-require-git")]
#[test_case("--follow", &["--no-follow"] ; "follow")]
#[test_case("--absolute-path", &["--relative-path"] ; "absolute-path")]
#[test_case("-u", &["--ignore", "--no-hidden"] ; "u")]
#[test_case("-uu", &["--ignore", "--no-hidden"] ; "uu")]
fn test_opposing(flag: &str, opposing_flags: &[&str]) {
    let te = TestEnv::new(DEFAULT_DIRS, DEFAULT_FILES);

    let mut flags = vec![flag];
    flags.extend_from_slice(opposing_flags);
    let out_no_flags = te.assert_success_and_get_normalized_output(".", &[]);
    let out_opposing_flags = te.assert_success_and_get_normalized_output(".", &flags);

    assert_eq!(
        out_no_flags,
        out_opposing_flags,
        "{} should override {}",
        opposing_flags.join(" "),
        flag
    );
}

#[test_case(&["-u", "--ignore"], &["--hidden"] ; "u ignore")]
#[test_case(&["-u", "--no-hidden"], &["--no-ignore"] ; "u no-hidden")]
#[test_case(&["--no-hidden", "-u"], &["--no-ignore"] ; "no-hidden u")]
fn test_unrestricted_partial_override(flags: &[&str], expected_flags: &[&str]) {
    let te = TestEnv::new(DEFAULT_DIRS, DEFAULT_FILES);

    assert_eq!(
        te.assert_success_and_get_normalized_output(".", flags),
        te.assert_success_and_get_normalized_output(".", expected_flags),
    );
}

/// Print error if search pattern starts with a dot and --hidden is not set
/// (Unix only, hidden files on Windows work differently)
#[test]
#[cfg(unix)]
fn test_error_if_hidden_not_set_and_pattern_starts_with_dot() {
    let te = TestEnv::new(&[], &[".gitignore", ".whatever", "non-hidden"]);

    te.assert_failure(&["^\\.gitignore"]);
    te.assert_failure(&["--glob", ".gitignore"]);

    te.assert_output(&["--hidden", "^\\.gitignore"], ".gitignore");
    te.assert_output(&["--hidden", "--glob", ".gitignore"], ".gitignore");
    te.assert_output(&[".gitignore"], "");
}

#[test]
fn test_strip_cwd_prefix_search_paths() {
    let te = TestEnv::new(
        &["a/b/c"],
        &["a/fileA", "a/b/fileB", "a/b/c/fileC", "a/-file"],
    );

    for paths in [
        vec!["--search-path=.", "--search-path=b/c"],
        vec!["", ".", "b/c"],
    ] {
        let mut args = vec!["-C", "a", "--type", "f", "--exclude", "b"];
        args.extend_from_slice(&paths);
        te.assert_output(
            &args,
            "./-file
            ./fileA
            b/c/fileC",
        );

        for mode in ["--strip-cwd-prefix=auto", "--strip-cwd-prefix=never"] {
            let mut args = args.clone();
            args.push(mode);
            te.assert_output(
                &args,
                "./-file
                ./fileA
                b/c/fileC",
            );
        }

        for mode in ["--strip-cwd-prefix", "--strip-cwd-prefix=always"] {
            let mut args = args.clone();
            args.push(mode);
            te.assert_output(
                &args,
                "./-file
                fileA
                b/c/fileC",
            );
            args.push("--print0");
            te.assert_output(
                &args,
                "./-fileNULL
                fileANULL
                b/c/fileCNULL",
            );
        }
    }
}

#[test]
fn test_strip_cwd_prefix() {
    let te = TestEnv::new(DEFAULT_DIRS, DEFAULT_FILES);

    te.assert_output(
        &["--strip-cwd-prefix", "."],
        "a.foo
        e1 e2
        one/
        one/b.foo
        one/two/
        one/two/c.foo
        one/two/C.Foo2
        one/two/three/
        one/two/three/d.foo
        one/two/three/directory_foo/
        symlink",
    );
}

/// When fd is ran from a non-existent working directory, but an existent
/// directory is passed in the arguments, it should still run fine
#[test]
#[cfg(all(not(windows), not(target_os = "illumos")))]
fn test_invalid_cwd() {
    let te = TestEnv::new(&[], &[]);

    let root = te.test_root().join("foo");
    fs::create_dir(&root).unwrap();
    std::env::set_current_dir(&root).unwrap();
    fs::remove_dir(&root).unwrap();

    let output = std::process::Command::new(te.test_exe())
        .arg("query")
        .arg(te.test_root())
        .output()
        .unwrap();

    if !output.status.success() {
        panic!("{output:?}");
    }
}

/// Test behavior of .git directory with various flags
#[test]
fn test_git_dir() {
    let te = TestEnv::new(
        &[".git/one", "other_dir/.git", "nested/dir/.git"],
        &[
            ".git/one/foo.a",
            ".git/.foo",
            ".git/a.foo",
            "other_dir/.git/foo1",
            "nested/dir/.git/foo2",
        ],
    );

    te.assert_output(
        &["--hidden", "foo"],
        ".git/one/foo.a
        .git/.foo
        .git/a.foo
        other_dir/.git/foo1
        nested/dir/.git/foo2",
    );
    te.assert_output(&["--no-ignore", "foo"], "");
    te.assert_output(
        &["--hidden", "--no-ignore", "foo"],
        ".git/one/foo.a
         .git/.foo
         .git/a.foo
         other_dir/.git/foo1
         nested/dir/.git/foo2",
    );
    te.assert_output(
        &["--hidden", "--no-ignore-vcs", "foo"],
        ".git/one/foo.a
         .git/.foo
         .git/a.foo
         other_dir/.git/foo1
         nested/dir/.git/foo2",
    );
}

#[test]
fn test_gitignore_parent() {
    let te = TestEnv::new(&["sub"], &[".abc", "sub/.abc"]);

    fs::File::create(te.test_root().join(".gitignore"))
        .unwrap()
        .write_all(b".abc\n")
        .unwrap();

    te.assert_output_subdirectory("sub", &["--hidden"], "");
    te.assert_output_subdirectory("sub", &["--hidden", "--search-path", "."], "");
}

#[test]
fn test_hyperlink() {
    let te = TestEnv::new(DEFAULT_DIRS, DEFAULT_FILES);

    #[cfg(unix)]
    let hostname = nix::unistd::gethostname().unwrap().into_string().unwrap();
    #[cfg(not(unix))]
    let hostname = "/";

    let expected = format!(
        "\x1b]8;;file://{}{}/a.foo\x1b\\a.foo\x1b]8;;\x1b\\",
        hostname,
        get_absolute_root_path(&te),
    );

    te.assert_output(&["--hyperlink=always", "a.foo"], &expected);
}

#[test]
fn test_ignore_contain() {
    let te = TestEnv::new(
        &["include", "exclude", "exclude/sub", "other"],
        &[
            "top",
            "include/foo",
            "exclude/CACHEDIR.TAG",
            "exclude/sub/nope",
            "other/ignoremyparent",
        ],
    );
    let expected = "include/
    include/foo
    symlink
    top";
    te.assert_output(
        &[
            "--ignore-contain=CACHEDIR.TAG",
            "--ignore-contain=ignoremyparent",
            ".",
        ],
        expected,
    );
}

#[test]
fn test_ignore_contain_precedence_over_depth_check() {
    let te = TestEnv::new(
        &["include", "exclude", "exclude/sub"],
        &[
            "top",
            "include/foo",
            "exclude/CACHEDIR.TAG",
            "exclude/sub/nope",
        ],
    );
    let expected = "include/foo";
    te.assert_output(
        &["--ignore-contain=CACHEDIR.TAG", "--min-depth=2", "."],
        expected,
    );
}

#[test]
fn test_ignore_contain_precedence_over_root_check() {
    let te = TestEnv::new(&["include"], &["CACHEDIR.TAG", "top", "include/foo"]);
    let expected = "";
    te.assert_output(&["--ignore-contain=CACHEDIR.TAG", "."], expected);
}

// The error message is probably OS-specific.
// This is also somewhat fragile as it depends on the error message
// from creating an executable, and the debug formatting of strings
// could possibly change in the future.
#[cfg(unix)]
#[test]
fn test_sanitize_exec_error_msg() {
    let mut te = TestEnv::new(&[], &[]);
    te.create_broken_symlink("Hello\x1b\r World!\x7fwith\u{9b}\u{1F600}\u{200B}a\u{FEFF}b")
        .expect("failed to create symlink");

    te.assert_error(&["Hello", "--exec", "{}"], 
        "[fd error]: Command not found: \"./Hello\\u{1b}\\r World!\\u{7f}with\\u{9b}\u{1F600}\\u{200b}a\\u{feff}b\""
        );
}

/// Regression test for the output-buffering boundary in `src/exec/job.rs`.
///
/// Output is only buffered when *more than* one thread runs. At exactly one
/// thread the exec'd command inherits fd's stdio, so it can read from stdin;
/// with two threads (strictly above the boundary) stdin is closed for the
/// command. The boundary value itself is what distinguishes the two variants of
/// the comparison, so this test pinpoints it.
#[cfg(unix)]
#[test]
fn test_exec_threads_one_inherits_stdin_d62e987f() {
    let te = TestEnv::new(&[], &["a.foo"]);
    let stdin_path = te.test_root().join("stdin-input");
    fs::write(&stdin_path, "piped-value\n").expect("failed to write stdin fixture");

    // Reads a single line from stdin and echoes it back.
    let script = "read line; printf 'stdin=<%s>\\n' \"$line\"";

    let run_with_threads = |threads: &str| -> (Option<i32>, String) {
        let stdout_path = te.test_root().join(format!("fd-stdout-{threads}"));
        let stdout_file = fs::File::create(&stdout_path).expect("failed to create stdout file");
        let stdin_file = fs::File::open(&stdin_path).expect("failed to open stdin fixture");

        let status = std::process::Command::new(te.test_exe())
            .current_dir(te.test_root())
            .env("LS_COLORS", "")
            .arg("--no-global-ignore-file")
            .args(["--threads", threads, "a.foo", "--exec", "sh", "-c", script])
            .stdin(std::process::Stdio::from(stdin_file))
            .stdout(std::process::Stdio::from(stdout_file))
            .status()
            .expect("failed to run fd");

        let stdout = fs::read_to_string(&stdout_path).expect("failed to read fd stdout");
        (status.code(), stdout)
    };

    // Boundary value: exactly one thread means output is *not* buffered, so the
    // spawned command inherits fd's stdin and is able to consume the line from it.
    let (code, stdout) = run_with_threads("1");
    assert_eq!(
        code,
        Some(0),
        "`fd --threads 1 --exec` should succeed, stdout was: {stdout:?}"
    );
    assert_eq!(
        stdout.trim_end_matches('\n'),
        "stdin=<piped-value>",
        "at the --threads boundary value 1, output must not be buffered, so the \
         exec'd command should inherit fd's stdin and read \"piped-value\" (got {stdout:?})"
    );

    // Strictly above the boundary: two threads do buffer, so the command's stdin
    // is closed and it reads nothing at all. Same outcome in both code variants.
    let (code, stdout) = run_with_threads("2");
    assert_eq!(
        code,
        Some(0),
        "`fd --threads 2 --exec` should succeed, stdout was: {stdout:?}"
    );
    assert_eq!(
        stdout.trim_end_matches('\n'),
        "stdin=<>",
        "above the boundary (--threads 2) output is buffered, so the exec'd \
         command should not be able to read stdin (got {stdout:?})"
    );
}

/// A `--type` filter must exclude every entry that matches none of the requested types.
///
/// Sockets and pipes are excluded by their own type criteria, which combine as a union
/// with the criteria for files, directories and symlinks: an entry that violates only
/// the socket (or only the pipe) criterion still has to be filtered out. If those
/// criteria were combined with `&&` instead, a socket or pipe would leak into listings
/// that never asked for them.
#[cfg(all(unix, not(target_os = "redox")))]
#[test]
fn test_type_filter_excludes_unrequested_special_files_f1e7f8b5() {
    use std::os::unix::ffi::OsStrExt;
    use std::os::unix::net::UnixListener;

    let te = TestEnv::new(&["one/two"], &["regular.foo"]);
    let root = te.test_root();

    // A unix socket and a FIFO (pipe) inside the search root. The listener is kept
    // alive for the whole test so that the socket file stays valid.
    let _listener = UnixListener::bind(root.join("entry-socket")).expect("create unix socket");

    let fifo_path = root.join("entry-pipe");
    let fifo_c_path = std::ffi::CString::new(fifo_path.as_os_str().as_bytes())
        .expect("fifo path without NUL bytes");
    assert_eq!(
        unsafe { libc::mkfifo(fifo_c_path.as_ptr(), 0o644) },
        0,
        "create fifo"
    );

    // Only the requested type is listed. The socket and the pipe match neither the
    // requested type nor are they a file/directory/symlink, so they must be excluded.
    te.assert_output(&["--type", "f"], "regular.foo");
    te.assert_output(
        &["--type", "d"],
        "one/
        one/two/",
    );

    // Requesting the special types explicitly still lists exactly those entries.
    te.assert_output(&["--type", "s"], "entry-socket");
    te.assert_output(&["--type", "p"], "entry-pipe");
}

// Windows doesn't let us make files containing \x1b so only test on unix
#[cfg(unix)]
#[test]
fn test_sanitize_recursive_link_msg() {
    let mut te = TestEnv::new(&["loop"], &[]);
    te.create_symlink("loop", "loop/foo\x1bb")
        .expect("failed to create symlink");

    te.assert_error(
        &["--follow", "--show-errors", "foo"],
        "[fd error]: File system loop found: ./loop/foo\\x1Bb points to an ancestor ./loop",
    );
}

#[cfg(unix)]
#[test]
fn test_followed_char_device_ignored_by_default_c362fcdf() {
    let te = TestEnv::new(&[], &["regular.txt"]);

    // Create a temporary-dir fixture whose followed entry is a char device.
    // /dev/null is the one char device available without privileges; the walk
    // itself only scans the TestEnv temporary directory.
    std::os::unix::fs::symlink("/dev/null", te.test_root().join("null-device"))
        .expect("failed to create char-device symlink fixture");

    // A char device must be filtered out when a different file type is
    // explicitly requested via --type.
    te.assert_output(&["--follow", "--type", "file", "."], "regular.txt");

    // Sanity check that the fixture is really seen as a char device.
    te.assert_output(
        &["--follow", "--type", "char-device", "."],
        "null-device",
    );
}

#[test]
fn test_size_symlinks() {
    let mut te = TestEnv::new(&["subdir"], &[]);

    create_file_with_size(te.test_root().join("11_bytes.foo"), 11);
    te.create_symlink("11_bytes.foo", "link_to_file")
        .expect("failed to create file symlink");
    te.create_symlink("subdir", "link_to_dir")
        .expect("failed to create dir symlink");

    // Without --follow, symlinks are not regular files so --size skips them.
    te.assert_output(&["", "--size", "+0B"], "11_bytes.foo");
    te.assert_output(&["", "--size", "11B"], "11_bytes.foo");

    // With --follow, symlinks to regular files are followed and matched by target size.
    te.assert_output(
        &["", "--follow", "--size", "+0B"],
        "11_bytes.foo
        link_to_file",
    );
    te.assert_output(
        &["", "--follow", "--size", "11B"],
        "11_bytes.foo
        link_to_file",
    );
}

/// While fd prints results, it handles Ctrl-C itself: the results it has already found must be
/// flushed to the output instead of being lost when the process is killed by the signal.
///
/// The search is held up at a well defined point by reading the ignore file of the second search
/// path from a FIFO. That way the interrupt always arrives while fd is still searching and while
/// the results of the first search path are still buffered, i.e. not printed yet.
#[cfg(all(unix, not(target_os = "redox")))]
#[test]
fn test_interrupt_flushes_found_results_b12baf8d() {
    use std::ffi::CString;
    use std::io::Write as _;
    use std::os::unix::ffi::OsStrExt;
    use std::process::{Command, Stdio};
    use std::sync::mpsc;

    use nix::sys::signal::{Signal, kill};
    use nix::unistd::Pid;

    let te = TestEnv::new(&["files", "blocked"], &["files/a.foo", "files/b.foo"]);

    // fd reads the ignore file of a search path before it looks at the entries of that directory,
    // so reading 'blocked/.fdignore' from a FIFO holds the search exactly after the first search
    // path has been searched.
    let ignore_fifo = te.test_root().join("blocked").join(".fdignore");
    let ignore_fifo_c = CString::new(ignore_fifo.as_os_str().as_bytes()).unwrap();
    assert_eq!(
        unsafe { libc::mkfifo(ignore_fifo_c.as_ptr(), 0o600) },
        0,
        "could not create the FIFO '{}'",
        ignore_fifo.display()
    );

    let mut child = Command::new(te.test_exe())
        .current_dir(te.test_root())
        // Consistent color setup and no user specific global ignore file
        .env("LS_COLORS", "")
        .args([
            "--no-global-ignore-file",
            // Colored output is what makes fd print the results instead of piping them
            "--color=always",
            // A single worker thread makes the traversal order deterministic
            "--threads",
            "1",
            // Keep the results buffered (and thus unprinted) until the search finishes
            "--max-buffer-time",
            "600000",
            "foo",
            "files",
            "blocked",
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("could not start fd");

    // Opening a FIFO for writing only succeeds once fd has opened it for reading, so this is a
    // reliable signal that the search is currently blocked in the middle of the traversal.
    let (open_tx, open_rx) = mpsc::channel();
    let fifo_path = ignore_fifo.clone();
    std::thread::spawn(move || {
        let _ = open_tx.send(std::fs::OpenOptions::new().write(true).open(&fifo_path));
    });

    let mut ignore_file_writer = match open_rx.recv_timeout(Duration::from_secs(30)) {
        Ok(Ok(file)) => file,
        other => {
            let _ = child.kill();
            let _ = child.wait();
            panic!(
                "fd never opened the ignore file '{}': {:?}",
                ignore_fifo.display(),
                other
            );
        }
    };

    kill(Pid::from_raw(child.id() as i32), Signal::SIGINT).expect("could not send SIGINT to fd");

    // Let the interrupted search finish reading the ignore file.
    let _ = ignore_file_writer.write_all(b"# interrupted\n");
    drop(ignore_file_writer);

    let output = child.wait_with_output().expect("could not wait for fd");
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);

    // The results found before the interrupt must still reach the user.
    assert!(
        stdout.contains("a.foo"),
        "fd lost the results it had already found when it was interrupted.\nstdout:\n---\n{}\n---\nstderr:\n---\n{}\n---",
        stdout,
        stderr
    );
}

#[cfg(unix)]
#[test]
fn test_exec_with_color_and_ignored_sigint_cb57fa8b() {
    use std::os::unix::process::CommandExt;
    use std::process::Command;

    let te = TestEnv::new(DEFAULT_DIRS, DEFAULT_FILES);

    // Spawn fd with SIGINT ignored (as shells do for asynchronous jobs) and
    // colors forced on. Both `--exec` and `--exec-batch` must still run the
    // command and must not print fd's own path listing.
    let run_fd = |args: &[&str]| {
        let mut cmd = Command::new(te.test_exe());
        cmd.current_dir(te.test_root());
        cmd.arg("--no-global-ignore-file");
        cmd.env("LS_COLORS", "*.foo=31");
        cmd.args(args);
        unsafe {
            cmd.pre_exec(|| {
                nix::libc::signal(nix::libc::SIGINT, nix::libc::SIG_IGN);
                Ok(())
            });
        }
        cmd.output().expect("fd output")
    };

    // Printing mode (no command): fd prints styled matching paths itself.
    let printed = run_fd(&["--color=always", "a.foo"]);
    assert!(
        printed.status.success(),
        "fd failed: {}",
        String::from_utf8_lossy(&printed.stderr)
    );
    let printed_stdout = String::from_utf8_lossy(&printed.stdout);
    assert!(
        printed_stdout.contains("a.foo"),
        "missing path: {printed_stdout:?}"
    );
    assert!(
        printed.stdout.contains(&0x1b),
        "expected colorized output, got: {printed_stdout:?}"
    );

    // A child that sends SIGINT to fd must not affect it, because SIGINT was
    // inherited as ignored. Exec mode must finish normally, and only the
    // executed command's output may appear (no fd path listing, no styling).
    let signal_parent = "i=0; while [ $i -lt 20000 ]; do \
        kill -INT $PPID 2>/dev/null || break; i=$((i+1)); done; echo done";

    let exec = run_fd(&[
        "--color=always",
        "a.foo",
        "--exec",
        "sh",
        "-c",
        signal_parent,
    ]);
    assert!(
        exec.status.success(),
        "fd --exec failed: {}",
        String::from_utf8_lossy(&exec.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&exec.stdout), "done\n");
    assert!(
        !exec.stdout.contains(&0x1b),
        "unexpected styled output: {:?}",
        String::from_utf8_lossy(&exec.stdout)
    );

    let exec_batch = run_fd(&[
        "--color=always",
        "a.foo",
        "--exec-batch",
        "sh",
        "-c",
        signal_parent,
    ]);
    assert!(
        exec_batch.status.success(),
        "fd --exec-batch failed: {}",
        String::from_utf8_lossy(&exec_batch.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&exec_batch.stdout), "done\n");
    assert!(
        !exec_batch.stdout.contains(&0x1b),
        "unexpected styled output: {:?}",
        String::from_utf8_lossy(&exec_batch.stdout)
    );
}

/// A directory listing must style a directory and a symlink differently from a
/// regular file. The style of each entry is chosen from the file type reported
/// by `Colorable::file_type`; an entry whose type is unknown renders with the
/// plain regular-file style, so directories and symlinks would lose their
/// distinct coloring.
#[test]
fn test_color_distinguishes_file_types_29e0cbeb() {
    // Strip ANSI SGR sequences, leaving the text the user sees.
    fn visible_text(line: &str) -> String {
        let mut out = String::new();
        let mut chars = line.chars();
        while let Some(c) = chars.next() {
            if c == '\u{1b}' {
                // Skip the CSI sequence up to and including its final byte.
                for c in chars.by_ref() {
                    if c.is_ascii_alphabetic() {
                        break;
                    }
                }
            } else {
                out.push(c);
            }
        }
        out
    }

    // The escape sequence that styles the given name within a line.
    fn style_before(line: &str, name: &str) -> String {
        let idx = line.find(name).expect("name must occur in its own line");
        let before = &line[..idx];
        match before.rfind('\u{1b}') {
            Some(index) => before[index..].to_string(),
            None => String::new(),
        }
    }

    let mut te = TestEnv::new(&["subdir"], &["regular.txt"]);
    te.create_symlink("regular.txt", "link")
        .expect("failed to create file symlink");

    // Distinct styles for directories, symlinks and regular files.
    let output = std::process::Command::new(te.test_exe())
        .current_dir(te.test_root())
        .env("LS_COLORS", "di=01;34:ln=01;36:fi=04;37")
        .args([
            "--no-global-ignore-file",
            "--color",
            "always",
            "--max-depth",
            "1",
            "^(link|regular\\.txt|subdir)$",
        ])
        .output()
        .expect("fd output");
    assert!(
        output.status.success(),
        "`fd --color always` failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let stdout = String::from_utf8_lossy(&output.stdout).to_string();
    let mut entries: Vec<(String, String)> = stdout
        .lines()
        .filter(|line| !line.is_empty())
        .map(|line| {
            let name = visible_text(line);
            let name = name.trim_end_matches('/').to_string();
            let style = style_before(line, &name);
            (name, style)
        })
        .collect();
    entries.sort();

    // The names are rendered as usual, whatever their type.
    let names: Vec<&str> = entries.iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(names, vec!["link", "regular.txt", "subdir"]);

    let style_of = |name: &str| -> String {
        entries
            .iter()
            .find(|(entry_name, _)| entry_name == name)
            .map(|(_, style)| style.clone())
            .unwrap_or_else(|| panic!("no output line for {name}"))
    };

    let regular_style = style_of("regular.txt");
    assert!(
        !regular_style.is_empty(),
        "the regular file should be styled: {stdout:?}"
    );
    assert_ne!(
        style_of("subdir"),
        regular_style,
        "a directory must not be styled like a regular file: {stdout:?}"
    );
    assert_ne!(
        style_of("link"),
        regular_style,
        "a symlink must not be styled like a regular file: {stdout:?}"
    );
    assert_ne!(
        style_of("subdir"),
        style_of("link"),
        "directories and symlinks must be styled differently: {stdout:?}"
    );
}

/// Run `fd --print0 --exec printf p=%s` for the given `args` and return the payloads that
/// the executed commands printed, asserting that one null separator was emitted for every
/// one of the `expected_commands` commands that ran.
#[cfg(not(windows))]
fn exec_nulls_payloads(te: &TestEnv, args: &[&str], expected_commands: usize) -> Vec<String> {
    let output = te.assert_success_and_get_output(".", args);

    let null_count = output.stdout.iter().filter(|&&byte| byte == 0).count();
    assert_eq!(
        null_count,
        expected_commands,
        "`fd {}` must terminate each of the {} executed commands with a null separator; stdout: {:?}",
        args.join(" "),
        expected_commands,
        String::from_utf8_lossy(&output.stdout)
    );

    // The payloads go straight to the inherited stdout of `printf`, so their position
    // relative to the separators is not deterministic; compare the payloads on their own.
    let stdout = String::from_utf8(
        output
            .stdout
            .into_iter()
            .filter(|&byte| byte != 0)
            .collect::<Vec<u8>>(),
    )
    .expect("utf-8 output");

    let mut payloads = stdout.split("p=").map(str::to_string).collect::<Vec<_>>();
    assert_eq!(
        payloads.first().map(String::as_str),
        Some(""),
        "unexpected bytes before the first command output; stdout without separators: {:?}",
        stdout
    );
    payloads.remove(0);
    payloads.sort_unstable();
    payloads
}

/// With `--threads=1` the command output is not buffered, so fd has to write the null
/// separator for every result itself once all commands have finished.
#[cfg(not(windows))]
#[test]
fn test_exec_nulls_single_thread_aeede775() {
    let te = TestEnv::new(DEFAULT_DIRS, DEFAULT_FILES);

    let payloads = exec_nulls_payloads(
        &te,
        &["foo", "--threads=1", "--print0", "--exec", "printf", "p=%s"],
        6,
    );

    assert_eq!(
        payloads,
        vec![
            "./a.foo",
            "./one/b.foo",
            "./one/two/C.Foo2",
            "./one/two/c.foo",
            "./one/two/three/d.foo",
            "./one/two/three/directory_foo",
        ],
        "each of the six executed commands must appear exactly once"
    );
}

/// With several threads the command output is buffered and flushed at the end; the payload
/// must be delivered exactly once, byte for byte, followed by a single null separator.
#[cfg(not(windows))]
#[test]
fn test_exec_nulls_buffered_output_aeede775() {
    let te = TestEnv::new(DEFAULT_DIRS, DEFAULT_FILES);

    let output = te.assert_success_and_get_output(
        ".",
        &[
            "a.foo",
            "--threads=2",
            "--print0",
            "--exec",
            "printf",
            "p=%s",
        ],
    );

    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "p=./a.foo\0",
        "exactly one command output followed by exactly one null separator was expected"
    );
    assert_eq!(&output.stdout[..], b"p=./a.foo\0");
}

/// Error classification for `--exec` failures (see `handle_cmd_error`).
///
/// `fd` distinguishes a command that could not be found from a command that
/// exists but could not be executed. Both cases exit with status 1, so the
/// classification is only observable in the message that is written to
/// stderr.
#[cfg(unix)]
mod cmd_error_classification_11f656be {
    use std::fs;
    use std::os::unix::fs::PermissionsExt;
    use std::process;

    use crate::testenv::TestEnv;

    /// Run *fd* the same way the shared test helpers do, but hand back the raw
    /// output so that both positive and negative stderr assertions are possible.
    fn run_fd(te: &TestEnv, args: &[&str]) -> process::Output {
        let mut cmd = process::Command::new(te.test_exe());
        cmd.current_dir(te.test_root());
        cmd.arg("--no-global-ignore-file");
        cmd.env("LS_COLORS", "");
        cmd.args(args);
        cmd.output().expect("fd output")
    }

    /// A command that exists but is not executable must be reported as an
    /// execution problem, not as a missing command.
    #[test]
    fn exec_permission_error_is_not_reported_as_not_found_11f656be() {
        let te = TestEnv::new(&[], &["notexecutable"]);
        let script = te.test_root().join("notexecutable");
        fs::set_permissions(&script, fs::Permissions::from_mode(0o644)).expect("chmod 644");

        let output = run_fd(&te, &["notexecutable", "--exec", "./notexecutable"]);
        let stderr = String::from_utf8_lossy(&output.stderr);

        assert_eq!(
            output.status.code(),
            Some(1),
            "executing a non-executable command should fail with status 1; stderr: {stderr}"
        );
        assert!(
            stderr.contains("Problem while executing command"),
            "expected the execution-failure message for a non-executable command, got: {stderr}"
        );
        assert!(
            !stderr.contains("Command not found"),
            "a non-executable command must not be classified as a missing command, got: {stderr}"
        );
    }

    /// Contrasting case: a command that genuinely does not exist is reported as
    /// missing. This anchors the wording the previous test rules out.
    #[test]
    fn exec_missing_command_is_reported_as_not_found_11f656be() {
        let te = TestEnv::new(&[], &["a.foo"]);

        let output = run_fd(
            &te,
            &["a.foo", "--exec", "./definitely_missing_command_11f656be"],
        );
        let stderr = String::from_utf8_lossy(&output.stderr);

        assert_eq!(
            output.status.code(),
            Some(1),
            "executing a missing command should fail with status 1; stderr: {stderr}"
        );
        assert!(
            stderr.contains("Command not found: \"./definitely_missing_command_11f656be\""),
            "expected the missing-command message, got: {stderr}"
        );
        assert!(
            !stderr.contains("Problem while executing command"),
            "a missing command must not be reported as an execution problem, got: {stderr}"
        );
    }
}

/// `--type socket` must recognize a Unix-domain socket as a socket, keep it out of
/// regular-file results, and an unfiltered search must still list it.
#[cfg(unix)]
#[test]
fn test_type_socket_fc65ff22() {
    use std::os::unix::net::UnixListener;

    let te = TestEnv::new(&["subdir"], &["regular.txt"]);

    // Bind a real socket file in the test root; it lives for the whole test.
    let socket_path = te.test_root().join("s.sock");
    let _listener = UnixListener::bind(&socket_path).expect("bind unix socket");

    // The socket is the only entry that `--type socket` should return.
    te.assert_output(&["--type", "socket"], "s.sock");

    // Regular files and directories are still reported normally...
    te.assert_output(&["--type", "file"], "regular.txt");
    te.assert_output(&["--type", "directory"], "subdir/");

    // ...and a plain unfiltered search still lists the socket.
    te.assert_output(&["s.sock"], "s.sock");
}

/// Create a named pipe (FIFO) at `path`.
#[cfg(all(unix, not(target_os = "redox")))]
fn create_fifo_c477d2e2<P: AsRef<Path>>(path: P) {
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt;

    let c_path = CString::new(path.as_ref().as_os_str().as_bytes()).expect("path without NUL");
    // SAFETY: `c_path` is a valid, NUL-terminated C string that outlives the call.
    let status = unsafe { libc::mkfifo(c_path.as_ptr(), 0o644) };
    assert_eq!(
        status,
        0,
        "mkfifo failed: {}",
        std::io::Error::last_os_error()
    );
}

/// A named pipe (FIFO) is a pipe: `--type pipe` must select it, while a file
/// type filter that does not ask for pipes must leave it out.
///
/// Only the detection of the FIFO file type distinguishes these results, which
/// is exactly the user-visible effect of telling pipes and regular files apart.
#[cfg(all(unix, not(target_os = "redox")))]
#[test]
fn test_type_pipe_lists_named_pipe_c477d2e2() {
    let te = TestEnv::new(&["pipes"], &["pipes/regular.foo"]);
    create_fifo_c477d2e2(te.test_root().join("pipes/named.pipe"));

    // A FIFO is a pipe, a regular file, a directory or a symlink are not pipes,
    // so `--type pipe` reports only the FIFO.
    te.assert_output_subdirectory("pipes", &["--type", "pipe"], "named.pipe");

    // The FIFO is not a regular file, so `--type file` must not report it.
    te.assert_output_subdirectory("pipes", &["--type", "file"], "regular.foo");

    // Requested types are a union: files and pipes together yield both entries.
    te.assert_output_subdirectory(
        "pipes",
        &["--type", "file", "--type", "pipe"],
        "named.pipe
        regular.foo",
    );

    // Without any type filter every entry kind is reported, the FIFO included.
    te.assert_output_subdirectory(
        "pipes",
        &[],
        "named.pipe
        regular.foo",
    );
}

/// A unix socket is not a regular file: `--type file` must not list it, while
/// `--type socket` must.
#[cfg(unix)]
#[test]
fn test_type_socket_77bffb7f() {
    use std::os::unix::net::UnixListener;

    let te = TestEnv::new(DEFAULT_DIRS, DEFAULT_FILES);
    // Keep the socket's directory (and with it the socket path) short: unix
    // socket paths are limited to about 100 bytes.
    let socket_dir = tempfile::Builder::new()
        .prefix("f")
        .tempdir()
        .expect("create temporary directory");
    let socket_path = socket_dir.path().join("s");
    let _listener = UnixListener::bind(&socket_path).expect("bind unix socket");

    // With no type filter, the socket is part of the results.
    te.assert_output_subdirectory(socket_dir.path(), &["s"], "s");
    // `--type socket` lists the socket.
    te.assert_output_subdirectory(socket_dir.path(), &["--type", "socket"], "s");
    // `--type file` lists regular files only, so the socket must be absent.
    te.assert_output_subdirectory(socket_dir.path(), &["--type", "file"], "");
}

/// Requesting only regular files must hide unrequested sockets, and requesting
/// sockets must show them.
#[cfg(unix)]
#[test]
fn test_type_file_excludes_unrequested_socket_f025e788() {
    use std::os::unix::net::UnixListener;

    let te = TestEnv::new(&["one/two"], &["regular.txt"]);
    let _listener = UnixListener::bind(te.test_root().join("s")).unwrap();

    te.assert_output(&["--type", "file"], "regular.txt");
    te.assert_output(&["--type", "socket"], "s");
}

/// Requesting only regular files must hide unrequested pipes, and requesting
/// pipes must show them.
#[cfg(all(unix, not(target_os = "redox")))]
#[test]
fn test_type_file_excludes_unrequested_pipe_f025e788() {
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt;

    let te = TestEnv::new(&["one/two"], &["regular.txt"]);
    let pipe_path = te.test_root().join("p");
    let c_path = CString::new(pipe_path.as_os_str().as_bytes()).unwrap();
    let rc = unsafe { libc::mkfifo(c_path.as_ptr(), 0o644) };
    assert_eq!(
        rc,
        0,
        "mkfifo failed: {}",
        std::io::Error::last_os_error()
    );

    te.assert_output(&["--type", "file"], "regular.txt");
    te.assert_output(&["--type", "pipe"], "p");
}

// A character device is neither a regular file, a directory, a symlink, a socket
// nor a pipe. It is only kept by the trailing "known file type" union in
// `FileTypes::should_ignore`; losing any member of that union makes device nodes
// invisible to every `--type` filter. Device nodes can only be created by root, so
// this test uses `/dev`, where `null` is a character device on every Unix system.
#[cfg(unix)]
#[test]
fn test_type_char_device_lists_device_nodes_19fe63d9() {
    use std::os::unix::fs::FileTypeExt;

    let file_type = fs::symlink_metadata("/dev/null")
        .expect("/dev/null to exist")
        .file_type();
    if !file_type.is_char_device() {
        // Unusual environment: there is no character device to check against.
        return;
    }

    let te = TestEnv::new(DEFAULT_DIRS, DEFAULT_FILES);

    // `null` is a character device, so `--type char-device` must list it.
    te.assert_output(&["--type", "char-device", "^null$", "/dev"], "/dev/null");

    // Device nodes are part of the accepted type union: requesting `file` on top of
    // `char-device` must still list the character device.
    te.assert_output(
        &["--type", "file", "--type", "char-device", "^null$", "/dev"],
        "/dev/null",
    );

    // Control: without the `char-device` type it is filtered out, as it is not a file.
    te.assert_output(&["--type", "file", "^null$", "/dev"], "");
}

/// A unix domain socket is a requestable file type on its own. `--type socket`
/// must list it even though none of the other type modifiers applies to it, and
/// it must stay out of a plain `--type file` search.
#[cfg(unix)]
#[test]
fn test_type_socket_8aad6e02() {
    use std::os::unix::net::UnixListener;

    let te = TestEnv::new(&[], &["normal.foo"]);
    let _listener =
        UnixListener::bind(te.test_root().join("a_socket")).expect("failed to bind a unix socket");

    te.assert_output(&["--type", "socket"], "a_socket");
    te.assert_output(&["--type", "file"], "normal.foo");
}

/// Create a FIFO (named pipe) at the given path.
#[cfg(all(unix, not(target_os = "redox")))]
fn create_fifo<P: AsRef<Path>>(path: P) -> std::io::Result<()> {
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt;

    let c_path = CString::new(path.as_ref().as_os_str().as_bytes()).expect("path without NUL");
    // SAFETY: `c_path` is a valid NUL-terminated path and stays alive across the call.
    let result = unsafe { libc::mkfifo(c_path.as_ptr(), 0o644) };
    if result == 0 {
        Ok(())
    } else {
        Err(std::io::Error::last_os_error())
    }
}

/// A FIFO is a requestable file type as well: `--type pipe` must list it, while
/// neither `--type socket` nor `--type file` may show it.
#[cfg(all(unix, not(target_os = "redox")))]
#[test]
fn test_type_pipe_8aad6e02() {
    let te = TestEnv::new(&[], &["normal.foo"]);
    create_fifo(te.test_root().join("a_fifo")).expect("failed to create a FIFO");

    te.assert_output(&["--type", "pipe"], "a_fifo");
    te.assert_output(&["--type", "socket"], "");
    te.assert_output(&["--type", "file"], "normal.foo");
}

/// `--owner <user>`/`--owner :<group>` keeps only files owned by that user/group, so a
/// filter naming an owner that does not own the test files must drop them (and must not be
/// turned into a no-op by `OwnerFilter::filter_ignore`).
#[cfg(unix)]
#[test]
fn test_owner_other_owner_excluded_d6890d4d() {
    let te = TestEnv::new(DEFAULT_DIRS, DEFAULT_FILES);

    // A user id that cannot own the freshly created test files.
    let uid = Uid::current().as_raw();
    let other_uid = if uid == 0 { 1 } else { 0 };
    te.assert_output(&["--owner", &other_uid.to_string(), "a.foo"], "");

    // Same expectation through the group half of the filter.
    let gid = Gid::current().as_raw();
    let other_gid = if gid == 0 { 1 } else { 0 };
    te.assert_output(&["--owner", &format!(":{other_gid}"), "a.foo"], "");
}

/// The matching half of the same filter must still be honored: files owned by the requested
/// user/group are listed, and excluding a different owner leaves them listed.
#[cfg(unix)]
#[test]
fn test_owner_matching_owner_retained_d6890d4d() {
    let te = TestEnv::new(DEFAULT_DIRS, DEFAULT_FILES);

    let uid = Uid::current().as_raw();
    let other_uid = if uid == 0 { 1 } else { 0 };
    te.assert_output(&["--owner", &uid.to_string(), "a.foo"], "a.foo");
    te.assert_output(&["--owner", &format!("!{other_uid}"), "a.foo"], "a.foo");

    let gid = Gid::current().as_raw();
    let other_gid = if gid == 0 { 1 } else { 0 };
    te.assert_output(&["--owner", &format!(":{gid}"), "a.foo"], "a.foo");
    te.assert_output(&["--owner", &format!(":!{other_gid}"), "a.foo"], "a.foo");
}

/// `--list-details` has to drive this host's own `ls` flavour. On macOS that is the BSD
/// `ls` (`-l -h -d`, plus `-G` when colours are requested), whose long listing is one plain
/// `ls -l`-style line per entry. The GNU flavour asks for `--color=<when>` instead, and
/// Apple's `ls` honours that even when its output is a pipe, so ending up on the GNU
/// flavour is visible in user-facing output: the entries get wrapped in ANSI escapes.
#[cfg(all(unix, target_os = "macos"))]
#[test]
fn test_list_details_uses_host_ls_7f84418d() {
    let te = TestEnv::new(&["subdir"], &["a.txt", "b.rs"]);
    let pattern = r"^(a\.txt|b\.rs|subdir)$";

    // Once with fd's auto colouring (a pipe, so no colours) and once with colours forced.
    for color_args in [&[][..], &["--color=always"][..]] {
        let mut args = vec!["--max-depth=1"];
        args.extend_from_slice(color_args);
        args.push("--list-details");
        args.push(pattern);

        let output = te.assert_success_and_get_output(".", &args);
        let stdout = String::from_utf8_lossy(&output.stdout).to_string();
        let stderr = String::from_utf8_lossy(&output.stderr).to_string();

        assert!(
            stderr.is_empty(),
            "`fd {}` complained about the listing command on stderr: {stderr:?}",
            args.join(" ")
        );
        assert!(
            !stdout.contains('\u{1b}'),
            "`fd {}` did not print this host's plain `ls` long listing, but a coloured one:\n{stdout}",
            args.join(" ")
        );

        let mut entries: Vec<String> = Vec::new();
        for line in stdout.lines().filter(|line| !line.is_empty()) {
            let mode: String = line.chars().take(10).collect();
            assert!(
                mode.len() == 10
                    && matches!(mode.chars().next(), Some('-' | 'd'))
                    && mode.chars().skip(1).all(|c| "rwxstST-".contains(c)),
                "`fd {}` printed a line that is not an `ls -l` long listing: {line:?}",
                args.join(" ")
            );
            let name = line.rsplit(' ').next().unwrap_or_default();
            entries.push(name.trim_start_matches("./").to_string());
        }
        entries.sort();

        let expected: Vec<String> = ["a.txt", "b.rs", "subdir"]
            .iter()
            .map(|name| name.to_string())
            .collect();
        assert_eq!(
            entries,
            expected,
            "`fd {}` did not list exactly the planted entries:\n{stdout}",
            args.join(" ")
        );
    }
}

/// Smart case must also treat an uppercase literal inside a character class as an
/// uppercase character: `[C].foo` is case-sensitive, `[c].foo` stays case-insensitive.
#[test]
fn test_smart_case_class_literal_cda1a0da() {
    let te = TestEnv::new(DEFAULT_DIRS, DEFAULT_FILES);

    // Only lowercase literals in the class: smart case leaves matching insensitive.
    te.assert_output(
        &["[c].foo"],
        "one/two/c.foo
        one/two/C.Foo2",
    );

    // An uppercase literal in the class makes the whole pattern case-sensitive, so
    // `[F]oo` matches only the odd-cased name, not every `*foo`.
    te.assert_output(&["[F]oo"], "one/two/C.Foo2");

    // The literal is inspected even when the class holds other items too.
    te.assert_output(&["[cC].foo"], "one/two/c.foo");
}

