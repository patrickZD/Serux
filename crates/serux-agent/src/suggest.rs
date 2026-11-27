//! Commands the model suggests in its answer (T141, ADR-0042, DESIGN.md 4.8.1).
//!
//! A pure function of the answer text. The commands are cut out here, by the
//! backend, so that a click carries an id and never the text: the window cannot
//! swap the command between the display and the click. The text is untrusted
//! model text and is classified like any other (RL-04).

#[cfg(test)]
#[path = "suggest_tests.rs"]
mod tests;

/// The longest command line that is offered.
pub const MAX_COMMAND_BYTES: usize = 1024;

/// Fence labels of a block that may hold a shell or console command. A block
/// labelled with a programming language or a data format is not a command.
const COMMAND_LABELS: [&str; 8] = [
    "", "sh", "bash", "shell", "zsh", "console", "terminal", "text",
];

/// Cut the commands out of the fenced code blocks of `text`: a block counts
/// when it holds exactly one non-blank line, that line is a plain command
/// (no comment, no line continuation, no control character) and the block's
/// label is a shell one. A leading `$ ` prompt is dropped. The same command in
/// two blocks is offered once. Anything else is not offered.
pub fn commands_in(text: &str) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    let mut lines = text.lines();
    while let Some(line) = lines.next() {
        let Some((mark, label)) = open_fence(line) else {
            continue;
        };
        let mut body: Vec<&str> = Vec::new();
        let mut closed = false;
        for inner in lines.by_ref() {
            if closes(inner, mark) {
                closed = true;
                break;
            }
            body.push(inner);
        }
        if !closed {
            break;
        }
        if !COMMAND_LABELS.contains(&label.to_ascii_lowercase().as_str()) {
            continue;
        }
        if let Some(command) = single_command(&body) {
            if !found.contains(&command) {
                found.push(command);
            }
        }
    }
    found
}

/// The fence character, its length, and the label.
fn open_fence(line: &str) -> Option<((char, usize), &str)> {
    let rest = strip_indent(line)?;
    let ch = rest.chars().next().filter(|c| matches!(c, '`' | '~'))?;
    let n = rest.chars().take_while(|c| *c == ch).count();
    if n < 3 {
        return None;
    }
    let label = rest[n..].split_whitespace().next().unwrap_or("");
    if label.contains('`') {
        return None;
    }
    Some(((ch, n), label))
}

fn closes(line: &str, (ch, n): (char, usize)) -> bool {
    let Some(rest) = strip_indent(line) else {
        return false;
    };
    let run = rest.chars().take_while(|c| *c == ch).count();
    run >= n && rest[run..].trim().is_empty()
}

/// At most three spaces of indent, as in Markdown.
fn strip_indent(line: &str) -> Option<&str> {
    let rest = line.trim_start_matches(' ');
    (line.len() - rest.len() <= 3).then_some(rest)
}

fn single_command(body: &[&str]) -> Option<String> {
    let mut lines = body.iter().map(|l| l.trim()).filter(|l| !l.is_empty());
    let line = lines.next()?;
    if lines.next().is_some() {
        return None;
    }
    let line = line.strip_prefix("$ ").unwrap_or(line).trim();
    let plain = !line.is_empty()
        && line.len() <= MAX_COMMAND_BYTES
        && !line.starts_with('#')
        && !line.ends_with('\\')
        && !line.chars().any(char::is_control);
    plain.then(|| line.to_owned())
}
