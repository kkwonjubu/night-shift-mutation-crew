use crate::prelude::*;

/// `--generate man-markdown` indents the REQUEST_ITEM definitions that are
/// indented in the help text itself. Paragraphs that come before or after
/// that block must keep the two-space continuation indent of the
/// `[REQUEST_ITEM ...]` entry instead of the four-space indent used inside the
/// block.
#[test]
fn man_markdown_keeps_deindented_paragraphs_abaa6cb5() {
    let assert = get_command().args(["--generate", "man-markdown"]).assert();
    let output = assert.get_output();
    assert!(output.status.success());
    let markdown = std::str::from_utf8(&output.stdout).unwrap();

    for paragraph in [
        "Optional key-value pairs to be included in the request.",
        "An `@` prefix can be used to read a value from a file.",
        "A backslash can be used to escape special characters",
        "To construct a complex JSON object",
    ] {
        assert!(
            markdown.contains(&format!("\n  {paragraph}")),
            "`{paragraph}` is not rendered at the list continuation indent:\n{markdown}"
        );
        assert!(
            !markdown.contains(&format!("\n    {paragraph}")),
            "`{paragraph}` is rendered at the indented block indent"
        );
    }

    // Lines that belong to the indented block keep their four-space indent.
    assert!(markdown.contains("\n    Example: `numbers:=[1,2,3] enabled:=true`"));
}
