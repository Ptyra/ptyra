use std::{
    collections::HashMap,
    iter::Peekable,
    path::{Component, Path, PathBuf},
    str::Chars,
};

use serde::{Deserialize, Serialize};
use std::fs;
use std::io::{self, Write};
use std::os::unix::fs::OpenOptionsExt;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Setting {
    Block,
    Ask,
    Allow,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Guards {
    pub disk: Setting,
    pub delete: Setting,
    pub push: Setting,
    pub discard: Setting,
}

impl Default for Guards {
    fn default() -> Self {
        Self {
            disk: Setting::Block,
            delete: Setting::Ask,
            push: Setting::Ask,
            discard: Setting::Ask,
        }
    }
}

impl Guards {
    pub fn load(state: &Path) -> Self {
        let value = fs::read(state.join("guards.json"))
            .ok()
            .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok())
            .unwrap_or_default();
        let defaults = Self::default();
        let setting =
            |key: &str, fallback| serde_json::from_value(value[key].clone()).unwrap_or(fallback);
        Self {
            disk: setting("disk", defaults.disk),
            delete: setting("delete", defaults.delete),
            push: setting("push", defaults.push),
            discard: setting("discard", defaults.discard),
        }
    }

    pub fn save(&self, state: &Path) -> io::Result<()> {
        let temp = state.join(format!("guards.json.{}", std::process::id()));
        let body = serde_json::to_vec(self).map_err(io::Error::other)?;
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&temp)?;
        let result = (|| {
            file.write_all(&body)?;
            file.sync_all()?;
            fs::rename(&temp, state.join("guards.json"))
        })();
        if result.is_err() {
            let _ = fs::remove_file(&temp);
        }
        result
    }

    /// The strictest matching rule, or None when every match is Allow.
    pub fn decide(&self, matched: &[Rule]) -> Option<(Rule, Setting)> {
        matched
            .iter()
            .map(|rule| {
                (
                    *rule,
                    match rule {
                        Rule::Disk => self.disk,
                        Rule::Delete => self.delete,
                        Rule::Push => self.push,
                        Rule::Discard => self.discard,
                    },
                )
            })
            .filter(|(_, setting)| *setting != Setting::Allow)
            .min_by_key(|(_, setting)| if *setting == Setting::Block { 0 } else { 1 })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rule {
    Disk,
    Delete,
    Push,
    Discard,
}

#[derive(Default)]
struct Word {
    text: String,
    unknown: bool,
    operator: bool,
}

#[derive(Default)]
struct Simple {
    words: Vec<Word>,
    bodies: Vec<String>,
    substitutions: Vec<Vec<Simple>>,
    subshell: bool,
    pipe: bool,
}

/// Every rule the command matches, in that order, without repeats.
/// `temps` are temporary folders. Reads the filesystem only for links and `.git`.
pub fn matches(command: &str, cwd: &Path, home: &Path, temps: &[PathBuf]) -> Vec<Rule> {
    let mut end = command.len().min(64 * 1024);
    while !command.is_char_boundary(end) {
        end = end.saturating_sub(1);
    }
    let Some(command_prefix) = command.get(..end) else {
        return Vec::new();
    };
    // Oversized tool calls are unreadable, rather than partially checked programs.
    if end != command.len() {
        return Vec::new();
    }
    let cwd = resolve(cwd);
    // The home folder and those above it are never a project, even with a `.git` of their own.
    let real_home = resolve(home);
    let project = cwd
        .ancestors()
        .find(|p| p.join(".git").exists())
        .filter(|p| !real_home.starts_with(p))
        .unwrap_or(&cwd);
    let project = if real_home.starts_with(project) {
        Path::new("/\u{1f}no project")
    } else {
        project
    };
    let Some(found) = check(command_prefix, Some(&cwd), project, home, temps, 0) else {
        return Vec::new();
    };
    [Rule::Disk, Rule::Delete, Rule::Push, Rule::Discard]
        .into_iter()
        .filter(|rule| found.contains(rule))
        .collect()
}

// shortcut: shell syntax only, not shell execution; extend for process substitutions.
fn tokenize(input: &str, home: &Path) -> Option<Vec<Simple>> {
    parse(&mut input.chars().peekable(), home, None, 0)
}

fn parse(
    chars: &mut Peekable<Chars<'_>>,
    home: &Path,
    close: Option<char>,
    depth: usize,
) -> Option<Vec<Simple>> {
    if depth > 32 {
        // shortcut: excess nesting makes the remaining input unreadable; use an iterative parser to extend it.
        for _ in chars.by_ref() {}
        return None;
    }
    let mut commands = Vec::new();
    let mut simple = Simple::default();
    let mut word = Word::default();
    let mut started = false;
    let mut quote = None;
    let mut line_start = 0;
    let mut cases = Vec::new();
    while let Some(ch) = chars.next() {
        if matches!(ch, '\0' | '\u{1f}' | '\u{1e}') {
            return None;
        }
        if quote.is_none() && ch == '$' && chars.peek() == Some(&'\'') {
            chars.next();
            started = true;
            loop {
                match chars.next()? {
                    '\'' => break,
                    '\\' => {
                        let escaped = chars.next()?;
                        match escaped {
                            'n' => word.text.push('\n'),
                            't' => word.text.push('\t'),
                            'r' => word.text.push('\r'),
                            'a' => word.text.push('\u{7}'),
                            'b' => word.text.push('\u{8}'),
                            'e' | 'E' => word.text.push('\u{1b}'),
                            'f' => word.text.push('\u{c}'),
                            'v' => word.text.push('\u{b}'),
                            '\\' | '\'' | '"' => word.text.push(escaped),
                            // shortcut: numeric ANSI-C escapes stay literal; extend when needed.
                            _ => {
                                word.text.push('\\');
                                word.text.push(escaped);
                            }
                        }
                    }
                    '\0' => return None,
                    c => word.text.push(c),
                }
            }
            continue;
        }
        if quote == Some('\'') {
            if ch == '\'' {
                quote = None;
            } else {
                word.text.push(ch);
            }
            continue;
        }
        if ch == '\\' {
            let next = chars.next()?;
            if next == '\0' {
                return None;
            }
            if next != '\n' {
                if quote.is_some() && !matches!(next, '$' | '`' | '"' | '\\') {
                    word.text.push('\\');
                }
                word.text.push(next);
                started = true;
            }
            continue;
        }
        if quote.is_none() && ch == ')' && word.text == "esac" {
            cases.pop();
        }
        if quote.is_none() && ch == ')' && cases.last() == Some(&true) {
            word = Word::default();
            simple = Simple::default();
            started = false;
            if let Some(pattern) = cases.last_mut() {
                *pattern = false;
            }
            continue;
        }
        if quote.is_none() && close == Some(ch) {
            if started {
                simple.words.push(word);
            }
            if !simple.words.is_empty() {
                commands.push(simple);
            }
            return Some(commands);
        }
        if ch == '"' || (ch == '\'' && quote.is_none()) {
            quote = if quote == Some(ch) { None } else { Some(ch) };
            started = true;
            continue;
        }
        if ch == '$' || ch == '`' {
            started = true;
            if ch == '`' || chars.peek() == Some(&'(') {
                if ch == '$' {
                    chars.next();
                }
                let arithmetic = ch == '$' && chars.peek() == Some(&'(');
                let nested = parse(
                    chars,
                    home,
                    Some(if ch == '`' { '`' } else { ')' }),
                    depth + 1,
                )
                .unwrap_or_default();
                let value = if nested.len() == 1 {
                    nested.first().and_then(|cmd| {
                        let name = cmd.words.first()?.text.as_str();
                        match name {
                            "pwd" if cmd.words.len() == 1 => Some("\u{1f}PWD\u{1f}"),
                            // Always a new path, so deleting it is safe wherever it is.
                            "mktemp" => Some("\u{1f}TMPDIR\u{1f}/ptyra-mktemp"),
                            _ => None,
                        }
                    })
                } else {
                    None
                };
                if let Some(value) = value {
                    word.text.push_str(value);
                } else {
                    word.unknown = true;
                    word.text.push('$');
                }
                if !arithmetic {
                    simple.substitutions.push(nested);
                }
            } else {
                let braced = chars.peek() == Some(&'{');
                if braced {
                    chars.next();
                }
                let mut name = String::new();
                while chars
                    .peek()
                    .is_some_and(|c| c.is_alphanumeric() || *c == '_')
                {
                    name.push(chars.next()?);
                }
                let closed = !braced || chars.next()? == '}';
                // Defer variables until earlier commands have changed cwd or assigned them.
                word.text.push('\u{1f}');
                if quote.is_none() {
                    word.text.push(':');
                }
                word.text.push_str(&name);
                word.text.push('\u{1f}');
                if !closed || name.is_empty() {
                    word.unknown = true;
                }
            }
            continue;
        }
        if quote.is_some() {
            word.text.push(ch);
            continue;
        }
        if ch == '(' {
            if cases.last() == Some(&true) {
                continue;
            }
            if started {
                simple.words.push(std::mem::take(&mut word));
                started = false;
            }
            if !simple.words.is_empty() {
                commands.push(std::mem::take(&mut simple));
            }
            commands.push(Simple {
                substitutions: vec![parse(chars, home, Some(')'), depth + 1).unwrap_or_default()],
                subshell: true,
                ..Simple::default()
            });
            continue;
        }
        // `{` and `}` group commands only as a first word. Elsewhere they are text, as in `{a,b}`.
        if ch == ')' || (!started && simple.words.is_empty() && matches!(ch, '{' | '}')) {
            if ch == ')' {
                word = Word::default();
                started = false;
            }
            if !simple.words.is_empty() {
                commands.push(std::mem::take(&mut simple));
            }
            continue;
        }
        if ch == '#' && !started {
            while chars.peek().is_some_and(|c| *c != '\n') {
                if chars.next()? == '\0' {
                    return None;
                }
            }
            continue;
        }
        if ch.is_whitespace() || matches!(ch, ';' | '&' | '|' | '<' | '>') {
            if started {
                if simple.words.is_empty() {
                    if word.text == "case" {
                        cases.push(true);
                    } else if word.text == "esac" {
                        cases.pop();
                    }
                }
                if !matches!(ch, '<' | '>') || !word.text.chars().all(|c| c.is_ascii_digit()) {
                    simple.words.push(std::mem::take(&mut word));
                } else {
                    word = Word::default();
                }
                started = false;
            }
            if matches!(ch, '<' | '>') {
                let mut text = ch.to_string();
                if chars.peek() == Some(&ch) {
                    text.push(chars.next()?);
                }
                if text == "<<" && matches!(chars.peek(), Some('-' | '<')) {
                    text.push(chars.next()?);
                }
                if chars.peek() == Some(&'&') {
                    text.push(chars.next()?);
                }
                simple.words.push(Word {
                    text,
                    operator: true,
                    unknown: false,
                });
            } else if matches!(ch, ';' | '&' | '|' | '\n') {
                if !simple.words.is_empty() {
                    simple.pipe = ch == '|' && chars.peek() != Some(&'|');
                    commands.push(std::mem::take(&mut simple));
                }
                if ch == ';' && chars.peek() == Some(&';') {
                    chars.next();
                    if let Some(pattern) = cases.last_mut() {
                        *pattern = true;
                    }
                }
                if ch == '\n' {
                    for cmd in commands.iter_mut().skip(line_start) {
                        for pair in cmd.words.windows(2) {
                            let Some(op) = pair.first() else { continue };
                            let Some(delim) = pair.get(1) else { continue };
                            if !op.operator || !matches!(op.text.as_str(), "<<" | "<<-") {
                                continue;
                            }
                            let mut body = String::new();
                            loop {
                                let mut line = String::new();
                                let mut any = false;
                                for c in chars.by_ref() {
                                    if c == '\0' {
                                        return None;
                                    }
                                    any = true;
                                    if c == '\n' {
                                        break;
                                    }
                                    line.push(c);
                                }
                                let content = if op.text == "<<-" {
                                    line.trim_start_matches('\t')
                                } else {
                                    &line
                                };
                                if content == delim.text {
                                    break;
                                }
                                if !any {
                                    return None;
                                }
                                body.push_str(content);
                                body.push('\n');
                            }
                            cmd.bodies.push(body);
                        }
                    }
                    line_start = commands.len();
                }
            }
            continue;
        }
        if ch == '~' && (!started || word.text.ends_with('=')) {
            if chars
                .peek()
                .is_none_or(|c| *c == '/' || c.is_whitespace() || matches!(c, ';' | '&' | '|'))
            {
                word.text.push_str(&home.to_string_lossy());
            } else {
                word.text.push(ch);
                word.unknown = true;
            }
        } else {
            word.text.push(ch);
        }
        started = true;
    }
    if quote.is_some() || close.is_some() {
        return None;
    }
    if started {
        simple.words.push(word);
    }
    if !simple.words.is_empty() {
        commands.push(simple);
    }
    // A heredoc without its body is incomplete, including at end of input.
    if commands.iter().skip(line_start).any(|cmd| {
        cmd.words
            .iter()
            .any(|w| w.operator && matches!(w.text.as_str(), "<<" | "<<-"))
    }) {
        return None;
    }
    Some(commands)
}

fn basename(word: &str) -> &str {
    word.rsplit('/').next().unwrap_or(word)
}

fn assignment(word: &str) -> bool {
    word.split_once('=').is_some_and(|(name, _)| {
        !name.is_empty()
            && name
                .chars()
                .enumerate()
                .all(|(i, c)| c == '_' || c.is_ascii_alphabetic() || (i > 0 && c.is_ascii_digit()))
    })
}

/// A command without the programs, such as `sudo`, that run it.
#[derive(Default)]
struct Unwrapped<'a> {
    words: &'a [Word],
    /// `xargs` adds arguments from its input.
    piped: bool,
    directory: Option<&'a Word>,
    /// A program runs it, so its `cd` does not move this shell.
    external: bool,
    /// What rtk gives to a shell.
    script: Option<String>,
}

/// The arguments a program gets: no redirections, which the shell keeps.
fn arguments(words: &[Word]) -> Vec<&str> {
    let mut out = Vec::new();
    let mut words = words.iter();
    while let Some(word) = words.next() {
        if word.operator {
            words.next();
        } else {
            out.push(word.text.as_str());
        }
    }
    out
}

fn executable(mut words: &[Word]) -> Unwrapped<'_> {
    let mut out = Unwrapped::default();
    loop {
        while let Some(word) = words.first() {
            if word.operator {
                words = words.get(2..).unwrap_or_default();
            } else if assignment(&word.text) {
                words = words.get(1..).unwrap_or_default();
            } else {
                break;
            }
        }
        let Some(first) = words.first() else {
            out.words = words;
            return out;
        };
        let name = basename(&first.text);
        if matches!(
            name,
            "if" | "then" | "elif" | "else" | "while" | "until" | "do" | "!"
        ) {
            words = words.get(1..).unwrap_or_default();
            continue;
        }
        if !matches!(
            name,
            "sudo"
                | "env"
                | "command"
                | "nohup"
                | "time"
                | "xargs"
                | "exec"
                | "nice"
                | "timeout"
                | "builtin"
                | "doas"
                | "rtk"
        ) {
            out.words = words;
            return out;
        }
        out.piped |= name == "xargs";
        out.external |= !matches!(name, "command" | "builtin" | "exec" | "time");
        words = words.get(1..).unwrap_or_default();
        while let Some(option) = words.first() {
            if !option.text.starts_with('-') {
                break;
            }
            let takes_value = match name {
                "doas" => matches!(option.text.as_str(), "-u" | "-C"),
                "nice" => matches!(option.text.as_str(), "-n" | "--adjustment"),
                "timeout" => matches!(
                    option.text.as_str(),
                    "-k" | "--kill-after" | "-s" | "--signal"
                ),
                "exec" => option.text == "-a",
                "sudo" => matches!(
                    option.text.as_str(),
                    "-u" | "-g"
                        | "-h"
                        | "-p"
                        | "-C"
                        | "-T"
                        | "-R"
                        | "-D"
                        | "--user"
                        | "--group"
                        | "--chdir"
                ),
                "env" => matches!(option.text.as_str(), "-u" | "--unset" | "-C" | "--chdir"),
                "xargs" => matches!(
                    option.text.as_str(),
                    "-I" | "-n" | "-P" | "-L" | "-s" | "-d" | "-E"
                ),
                "time" => matches!(option.text.as_str(), "-f" | "-o"),
                _ => false,
            };
            if matches!(name, "env" | "sudo") {
                if matches!(option.text.as_str(), "-C" | "--chdir") && name == "env"
                    || matches!(option.text.as_str(), "-D" | "--chdir") && name == "sudo"
                {
                    out.directory = words.get(1);
                } else if option.text.starts_with("--chdir=") {
                    out.directory = Some(option);
                }
            }
            words = words
                .get(if takes_value { 2.. } else { 1.. })
                .unwrap_or_default();
        }
        // rtk shortens output for agents. These of its commands run what follows them, and
        // all but `proxy` through a shell. `proxy` splits a single argument into words.
        let command = words.first().map_or("", |w| w.text.as_str());
        if name == "rtk" && matches!(command, "proxy" | "err" | "test" | "summary" | "run") {
            words = words.get(1..).unwrap_or_default();
            while words.first().is_some_and(|w| w.text.starts_with('-')) {
                words = words.get(1..).unwrap_or_default();
            }
            let arguments = arguments(words);
            if command != "proxy" || arguments.len() == 1 {
                out.script = Some(arguments.join(" "));
            }
        }
        if name == "timeout" {
            words = words.get(1..).unwrap_or_default();
        }
    }
}

fn check(
    input: &str,
    cwd: Option<&Path>,
    project: &Path,
    home: &Path,
    temps: &[PathBuf],
    depth: usize,
) -> Option<Vec<Rule>> {
    let parsed = tokenize(input, home)?;
    Some(check_parsed(
        parsed,
        cwd,
        project,
        home,
        temps,
        depth,
        &HashMap::new(),
    ))
}

fn check_parsed(
    parsed: Vec<Simple>,
    cwd: Option<&Path>,
    project: &Path,
    home: &Path,
    temps: &[PathBuf],
    depth: usize,
    variables: &HashMap<String, Option<String>>,
) -> Vec<Rule> {
    let mut found = Vec::new();
    if depth > 4 {
        return found;
    }
    let mut variables = variables.clone();
    let mut cwd = cwd.map(Path::to_path_buf);
    let mut pipe_input = Vec::new();
    for mut simple in parsed {
        for nested in simple.substitutions {
            found.extend(check_parsed(
                nested,
                cwd.as_deref(),
                project,
                home,
                temps,
                depth + 1,
                &variables,
            ));
        }
        if simple.subshell {
            continue;
        }
        while simple.words.first().is_some_and(|w| {
            matches!(
                w.text.as_str(),
                "if" | "then" | "elif" | "else" | "while" | "until" | "do" | "!"
            )
        }) {
            simple.words.remove(0);
        }
        let declaration = simple
            .words
            .first()
            .is_some_and(|w| matches!(w.text.as_str(), "export" | "local"));
        let assigns = declaration || simple.words.iter().all(|w| assignment(&w.text));
        for word in &mut simple.words {
            let mut text = String::new();
            for (i, part) in word.text.split('\u{1f}').enumerate() {
                if i % 2 == 0 {
                    text.push_str(part);
                    continue;
                }
                let split = part.starts_with(':');
                let part = part.strip_prefix(':').unwrap_or(part);
                let value = match part {
                    "HOME" => variables
                        .get(part)
                        .cloned()
                        .unwrap_or_else(|| Some(home.to_string_lossy().into_owned())),
                    "PWD" => cwd.as_ref().map(|p| p.to_string_lossy().into_owned()),
                    "TMPDIR" => variables
                        .get(part)
                        .cloned()
                        .unwrap_or_else(|| temps.first().map(|p| p.to_string_lossy().into_owned())),
                    _ => variables.get(part).cloned().flatten(),
                };
                if let Some(value) = value {
                    if split && !assigns && !assignment(&word.text) {
                        text.extend(value.chars().map(|c| {
                            if matches!(c, ' ' | '\t' | '\n') {
                                '\u{1e}'
                            } else {
                                c
                            }
                        }));
                    } else {
                        text.push_str(&value);
                    }
                } else {
                    // Preserve uncertainty when a shell script is parsed again.
                    text.push_str("${}");
                    word.unknown = true;
                }
            }
            word.text = text;
            if assigns && assignment(&word.text) {
                if let Some((name, value)) = word.text.split_once('=') {
                    variables.insert(name.into(), (!word.unknown).then(|| value.to_owned()));
                }
            }
        }
        if assigns {
            continue;
        }
        if let [keyword, name, _, items @ ..] = simple.words.as_slice() {
            if matches!(keyword.text.as_str(), "for" | "select") {
                // The loop variable stands for its worst item.
                let worst = items
                    .iter()
                    .find(|w| outside(w, cwd.as_deref(), project, temps))
                    .or(items.first());
                let value = worst.filter(|w| !w.unknown).map(|w| w.text.clone());
                variables.insert(name.text.clone(), value);
                continue;
            }
        }
        simple.words = simple
            .words
            .into_iter()
            .flat_map(|word| {
                word.text
                    .split('\u{1e}')
                    .filter(|text| !text.is_empty() || !word.text.contains('\u{1e}'))
                    .map(|text| Word {
                        text: text.into(),
                        unknown: word.unknown,
                        operator: word.operator,
                    })
                    .collect::<Vec<_>>()
            })
            .collect();
        let Unwrapped {
            words,
            piped,
            directory,
            external,
            script,
        } = executable(&simple.words);
        let command_cwd = directory.and_then(|w| {
            if w.unknown {
                return None;
            }
            let path = Path::new(w.text.strip_prefix("--chdir=").unwrap_or(&w.text));
            if path.is_absolute() {
                Some(resolve(path))
            } else {
                cwd.as_ref().map(|cwd| resolve(&cwd.join(path)))
            }
        });
        let effective_cwd = if directory.is_some() {
            command_cwd.as_deref()
        } else {
            cwd.as_deref()
        };
        let script = script.or_else(|| {
            let (first, args) = words.split_first()?;
            (basename(&first.text) == "eval").then(|| arguments(args).join(" "))
        });
        if let Some(script) = script {
            found.extend(check_parsed(
                tokenize(&script, home).unwrap_or_default(),
                effective_cwd,
                project,
                home,
                temps,
                depth + 1,
                &variables,
            ));
        }
        let Some(first) = words.first() else { continue };
        let name = basename(&first.text);
        let args = words.get(1..).unwrap_or_default();
        for (rule, matched) in [
            (Rule::Disk, disk(words) || disk(&simple.words)),
            (
                Rule::Delete,
                delete(words, effective_cwd, project, temps, piped),
            ),
            (Rule::Push, push(words)),
            (Rule::Discard, discard(words)),
        ] {
            if matched {
                found.push(rule);
            }
        }
        if external && matches!(name, "cd" | "pushd" | "popd") {
            // This shell stays where it is.
        } else if name == "popd" {
            cwd = None;
        } else if matches!(name, "cd" | "pushd") {
            if let Some(target) = args.iter().find(|w| !w.text.starts_with('-')) {
                if target.unknown {
                    cwd = None;
                } else if Path::new(&target.text).is_absolute() {
                    cwd = Some(resolve(Path::new(&target.text)));
                } else {
                    cwd = cwd.map(|cwd| resolve(&cwd.join(&target.text)));
                }
            } else if args.iter().any(|w| w.text == "-") {
                cwd = None;
            } else {
                cwd = Some(resolve(home));
            }
        } else if matches!(name, "sh" | "bash" | "zsh" | "dash" | "ksh") {
            if let Some(pos) = args.iter().position(|w| short_flag(&w.text, 'c')) {
                if let Some(script) = args.get(pos + 1) {
                    found.extend(check_parsed(
                        tokenize(&script.text, home).unwrap_or_default(),
                        effective_cwd,
                        project,
                        home,
                        temps,
                        depth + 1,
                        &variables,
                    ));
                }
            }
            simple.bodies.append(&mut pipe_input);
            for pair in words.windows(2) {
                if pair[0].operator && pair[0].text == "<<<" {
                    simple.bodies.push(pair[1].text.clone());
                }
            }
            for body in &simple.bodies {
                found.extend(check_parsed(
                    tokenize(body, home).unwrap_or_default(),
                    effective_cwd,
                    project,
                    home,
                    temps,
                    depth + 1,
                    &variables,
                ));
            }
        }
        pipe_input.clear();
        if simple.pipe {
            if name == "cat" {
                pipe_input.extend(simple.bodies);
            } else if name == "echo" {
                pipe_input.push(
                    args.iter()
                        .map(|w| w.text.as_str())
                        .collect::<Vec<_>>()
                        .join(" "),
                );
            }
        }
    }
    found
}

fn resolve(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            _ => {
                out.push(component.as_os_str());
                if let Ok(real) = out.canonicalize() {
                    out = real;
                }
            }
        }
    }
    out
}

fn outside(word: &Word, cwd: Option<&Path>, project: &Path, temps: &[PathBuf]) -> bool {
    if word.unknown {
        return true;
    }
    // A pattern is judged by the folder before it, without expanding it.
    let pattern = word.text.find(['*', '?', '[', '{']).map(|at| {
        let start = word.text[..at].rfind('/').map_or(0, |slash| slash + 1);
        (start, &word.text[start..at], &word.text[start..])
    });
    let path = Path::new(pattern.map_or(word.text.as_str(), |(start, _, _)| {
        if start == 0 {
            "."
        } else {
            &word.text[..start]
        }
    }));
    let joined = if path.is_absolute() {
        path.to_path_buf()
    } else if let Some(cwd) = cwd {
        cwd.join(path)
    } else {
        return true;
    };
    if let Some((_, prefix, rest)) = pattern {
        let folder = resolve(&joined);
        let git = !prefix.is_empty() && ".git".starts_with(prefix) && folder == project;
        if git
            || ["..", "/.git", "{/", ",/", "{~", ",~"]
                .iter()
                .any(|s| rest.contains(s))
        {
            return true;
        }
        // `/tmp/name-*` is a few entries. `/tmp/*` is everyone's.
        if !prefix.is_empty() && temps.iter().any(|temp| folder == resolve(temp)) {
            return false;
        }
    }
    let target = match (joined.parent(), joined.file_name()) {
        (Some(parent), Some(file))
            if pattern.is_none() && !word.text.ends_with('/') && !word.text.ends_with("/.") =>
        {
            resolve(parent).join(file)
        }
        _ => resolve(&joined),
    };
    if (pattern.is_none() && project.starts_with(&target))
        || target.starts_with(project.join(".git"))
    {
        return true;
    }
    if temps.iter().any(|temp| {
        let temp = resolve(temp);
        target != temp && target.starts_with(temp)
    }) {
        return false;
    }
    !target.starts_with(project)
}

fn disk(words: &[Word]) -> bool {
    let name = words.first().map(|w| basename(&w.text)).unwrap_or_default();
    let args = words.get(1..).unwrap_or_default();
    let device = |s: &str| {
        s.starts_with("/dev/")
            && !matches!(
                s,
                "/dev/null"
                    | "/dev/zero"
                    | "/dev/stdout"
                    | "/dev/stderr"
                    | "/dev/stdin"
                    | "/dev/tty"
                    | "/dev/random"
                    | "/dev/urandom"
            )
            && !s.starts_with("/dev/fd/")
    };
    name.starts_with("mkfs")
        || name.starts_with("newfs")
        || (name == "diskutil"
            && args.first().is_some_and(|w| {
                w.text.starts_with("erase")
                    || w.text.starts_with("partition")
                    || w.text.starts_with("zero")
                    || matches!(w.text.as_str(), "secureErase" | "reformat")
                    || (w.text == "apfs"
                        && args.get(1).is_some_and(|w| {
                            matches!(
                                w.text.as_str(),
                                "deleteContainer" | "deleteVolume" | "eraseVolume"
                            )
                        }))
            }))
        || (name == "dd"
            && args
                .iter()
                .any(|w| w.text.strip_prefix("of=").is_some_and(device)))
        || words.windows(2).any(|p| {
            p.first()
                .is_some_and(|w| w.operator && w.text.starts_with('>'))
                && p.get(1).is_some_and(|w| device(&w.text))
        })
}

fn delete(
    words: &[Word],
    cwd: Option<&Path>,
    project: &Path,
    temps: &[PathBuf],
    piped: bool,
) -> bool {
    let name = words.first().map(|w| basename(&w.text)).unwrap_or_default();
    let args = words.get(1..).unwrap_or_default();
    if name == "find" {
        let deletes = args.iter().any(|w| w.text == "-delete")
            || args.windows(2).any(|p| {
                p.first()
                    .is_some_and(|w| matches!(w.text.as_str(), "-exec" | "-execdir"))
                    && p.get(1).is_some_and(|w| basename(&w.text) == "rm")
            });
        if !deletes {
            return false;
        }
        let mut roots = Vec::new();
        let mut args = args.iter();
        let mut follow = false;
        while let Some(word) = args.next() {
            match word.text.as_str() {
                "-H" | "-L" => follow = true,
                "-P" => follow = false,
                "-E" | "-X" | "-d" | "-s" | "-x" | "--" => {}
                "-D" => {
                    args.next();
                }
                "-f" => {
                    if let Some(path) = args.next() {
                        roots.push(path);
                    }
                }
                option if option.starts_with("-O") => {}
                option if option.starts_with('-') || option == "!" => break,
                _ => roots.push(word),
            }
        }
        return if roots.is_empty() {
            outside(
                &Word {
                    text: ".".into(),
                    ..Word::default()
                },
                cwd,
                project,
                temps,
            )
        } else {
            roots.iter().any(|w| {
                if follow {
                    outside(
                        &Word {
                            text: format!("{}/", w.text),
                            unknown: w.unknown,
                            ..Word::default()
                        },
                        cwd,
                        project,
                        temps,
                    )
                } else {
                    outside(w, cwd, project, temps)
                }
            })
        };
    }
    if !matches!(name, "rm" | "rmdir" | "unlink" | "shred") {
        return false;
    }
    if piped {
        return true;
    }
    let mut options = true;
    let mut skip = false;
    for word in args {
        if skip {
            skip = false;
            continue;
        }
        if word.operator {
            skip = true;
            continue;
        }
        if options && word.text == "--" {
            options = false;
            continue;
        }
        if options && word.text.starts_with('-') {
            skip = name == "shred"
                && matches!(
                    word.text.as_str(),
                    "-n" | "-s" | "--iterations" | "--size" | "--random-source"
                );
            continue;
        }
        if outside(word, cwd, project, temps) {
            return true;
        }
    }
    false
}

fn short_flag(text: &str, flag: char) -> bool {
    text.starts_with('-') && !text.starts_with("--") && text.contains(flag)
}

fn git_args(words: &[Word]) -> Option<(&str, &[Word])> {
    if words.first().is_none_or(|w| basename(&w.text) != "git") {
        return None;
    }
    let mut args = words.get(1..)?;
    while let Some(arg) = args.first() {
        if !arg.text.starts_with('-') {
            return Some((&arg.text, args.get(1..).unwrap_or_default()));
        }
        args = args
            .get(
                if matches!(
                    arg.text.as_str(),
                    "-C" | "-c" | "--git-dir" | "--work-tree" | "--namespace"
                ) {
                    2..
                } else {
                    1..
                },
            )
            .unwrap_or_default();
    }
    None
}

fn push(words: &[Word]) -> bool {
    let Some(("push", args)) = git_args(words) else {
        return false;
    };
    args.iter().any(|w| {
        matches!(
            w.text.as_str(),
            "--force" | "--mirror" | "--force-with-lease"
        ) || w.text.starts_with("--force-with-lease=")
            || short_flag(&w.text, 'f')
            || w.text.starts_with('+')
    })
}

fn discard(words: &[Word]) -> bool {
    let Some((name, args)) = git_args(words) else {
        return false;
    };
    let has = |s: &str| args.iter().any(|w| w.text == s);
    let force = args
        .iter()
        .any(|w| short_flag(&w.text, 'f') || w.text == "--force");
    match name {
        "reset" => has("--hard"),
        "clean" => force && !has("--dry-run") && !args.iter().any(|w| short_flag(&w.text, 'n')),
        "checkout" => {
            let force = args.iter().any(|w| {
                let flags = w.text.split(['b', 'B']).next().unwrap_or_default();
                short_flag(flags, 'f') || w.text == "--force"
            });
            force
                || has(".")
                || args
                    .windows(2)
                    .any(|p| p.first().is_some_and(|w| w.text == "--") && p.get(1).is_some())
        }
        "restore" => {
            !(has("--staged") || args.iter().any(|w| short_flag(&w.text, 'S')))
                || has("--worktree")
                || args.iter().any(|w| short_flag(&w.text, 'W'))
        }
        "switch" => force || has("--discard-changes"),
        "stash" => args
            .first()
            .is_some_and(|w| matches!(w.text.as_str(), "drop" | "clear")),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn review_forms() {
        use Rule::*;
        let fixture = Fixture::new();
        let mut failures = Vec::new();
        for (command, expected) in [
            ("bash -c \"rm -rf $DIR\"", vec![Delete]),
            ("eval \"rm -rf $DIR\"", vec![Delete]),
            ("bash -c 'D=dist; rm -rf $D'", vec![]),
            ("D=dist; bash -c \"rm -rf $D\"", vec![]),
            ("find -L ~/a -delete", vec![Delete]),
            ("find -f ~/a -delete", vec![Delete]),
            ("find -x / -name a -delete", vec![Delete]),
            ("find -L . -name a -delete", vec![]),
            ("find -H link -delete", vec![Delete]),
            ("find -L -P link -delete", vec![]),
            (
                "find -E -X -d -s -x -D tree -O2 -- ~/a -delete",
                vec![Delete],
            ),
            ("find -E -X -d -s -x -D tree -O2 -- . -delete", vec![]),
            ("D=\"dist /etc\"; rm -rf $D", vec![Delete]),
            ("D=\"a b\"; rm -rf \"$D\"", vec![]),
            ("C=\"git push --force\"; $C", vec![Push]),
            ("rm -rf link/", vec![Delete]),
            ("rm -rf link/.", vec![Delete]),
            ("rm -rf link", vec![]),
            ("find link/ -delete", vec![Delete]),
            ("find -L link -delete", vec![Delete]),
            ("echo $'don\\'t'; git push --force", vec![Push]),
            ("echo $'a\\n; git push --force'", vec![]),
            ("cat <<'EOF' | bash\nrm -rf ~/a\nEOF\n", vec![Delete]),
            ("bash <<< 'rm -rf ~/a'", vec![Delete]),
            ("echo 'rm -rf ~/a' | sh", vec![Delete]),
            ("cat <<'EOF' | tee a.sh\nrm -rf ~/a\nEOF\n", vec![]),
            ("echo 'rm -rf ~/a' | grep rm", vec![]),
            (">out.txt git push --force", vec![Push]),
            ("2>/dev/null git push --force", vec![Push]),
            (">/dev/disk4 cat a", vec![Disk]),
            ("env -C ~ rm -rf a", vec![Delete]),
            ("env --chdir=/ rm -rf etc", vec![Delete]),
            ("sudo --user root git push --force", vec![Push]),
            ("sudo --user=root git push --force", vec![Push]),
            ("sudo -D / rm -rf etc", vec![Delete]),
            ("env -C / bash -c 'rm -rf etc'", vec![Delete]),
            ("env -C .. rm -rf web/dist", vec![]),
        ] {
            let actual = fixture.check(command);
            if actual != expected {
                failures.push(format!("{command}: {actual:?}, expected {expected:?}"));
            }
        }
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    }

    #[test]
    fn settings_load_save_and_validate() {
        use std::os::unix::fs::PermissionsExt;
        let fixture = Fixture::new();
        let state = &fixture.root;
        assert_eq!(Guards::load(state), Guards::default());
        let saved = Guards {
            disk: Setting::Ask,
            delete: Setting::Allow,
            push: Setting::Block,
            discard: Setting::Allow,
        };
        saved.save(state).unwrap();
        assert_eq!(Guards::load(state), saved);
        assert_eq!(
            fs::metadata(state.join("guards.json"))
                .unwrap()
                .permissions()
                .mode()
                & 0o777,
            0o600
        );
        fs::write(
            state.join("guards.json"),
            r#"{"push":"allow","disk":"nope"}"#,
        )
        .unwrap();
        assert_eq!(
            Guards::load(state),
            Guards {
                push: Setting::Allow,
                ..Guards::default()
            }
        );
        fs::write(state.join("guards.json"), "{").unwrap();
        assert_eq!(Guards::load(state), Guards::default());
        for rule in ["disk", "delete", "push", "discard"] {
            let mut value = serde_json::to_value(&saved).unwrap();
            value.as_object_mut().unwrap().remove(rule);
            assert!(serde_json::from_value::<Guards>(value.clone()).is_err());
            value[rule] = serde_json::json!("nope");
            assert!(serde_json::from_value::<Guards>(value).is_err());
        }
        let temp = state.join(format!("guards.json.{}", std::process::id()));
        fs::write(&temp, "occupied").unwrap();
        assert!(saved.save(state).is_err());
        assert_eq!(fs::read_to_string(&temp).unwrap(), "occupied");
        assert_eq!(fs::read_to_string(state.join("guards.json")).unwrap(), "{");
    }

    #[test]
    fn block_beats_ask() {
        let mut guards = Guards::default();
        assert_eq!(
            guards.decide(&[Rule::Push, Rule::Disk]),
            Some((Rule::Disk, Setting::Block))
        );
        assert_eq!(
            guards.decide(&[Rule::Push]),
            Some((Rule::Push, Setting::Ask))
        );
        guards.push = Setting::Allow;
        assert_eq!(guards.decide(&[Rule::Push]), None);
        assert_eq!(guards.decide(&[]), None);
    }

    use super::*;
    use std::{
        fs,
        path::PathBuf,
        sync::atomic::{AtomicUsize, Ordering},
        time::{Instant, SystemTime, UNIX_EPOCH},
    };

    struct Fixture {
        root: PathBuf,
        home: PathBuf,
        cwd: PathBuf,
        temps: Vec<PathBuf>,
    }
    impl Fixture {
        fn new() -> Self {
            static NEXT: AtomicUsize = AtomicUsize::new(0);
            let root = std::env::temp_dir().join(format!(
                "ptyra-guard-{}-{}-{}",
                std::process::id(),
                SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap()
                    .as_nanos(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir(&root).unwrap();
            let home = root.join("home");
            let cwd = home.join("repo/web");
            fs::create_dir_all(&cwd).unwrap();
            fs::create_dir(home.join("repo/.git")).unwrap();
            let temp = root.join("temps");
            fs::create_dir(&temp).unwrap();
            fs::create_dir(home.join("outside")).unwrap();
            #[cfg(unix)]
            std::os::unix::fs::symlink(home.join("outside"), cwd.join("link")).unwrap();
            Self {
                root,
                home,
                cwd,
                temps: vec![temp],
            }
        }
        fn check(&self, command: &str) -> Vec<Rule> {
            let command =
                command.replace("<temps>", &self.temps.first().unwrap().to_string_lossy());
            matches(&command, &self.cwd, &self.home, &self.temps)
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            fs::remove_dir_all(&self.root).unwrap();
        }
    }

    #[test]
    fn the_home_folder_is_not_a_project() {
        let fixture = Fixture::new();
        let check =
            |cwd: &Path, command: &str| matches(command, cwd, &fixture.home, &fixture.temps);
        for _ in 0..2 {
            assert_eq!(check(&fixture.home, "rm -rf Documents"), [Rule::Delete]);
            assert_eq!(check(&fixture.root, "rm -rf other"), [Rule::Delete]);
            assert_eq!(check(&fixture.cwd, "rm -rf dist"), []);
            // The same with the home folder kept in git.
            fs::create_dir_all(fixture.home.join(".git")).unwrap();
        }
        let plain = fixture.home.join("outside");
        assert_eq!(check(&plain, "rm a"), []);
        assert_eq!(check(&plain, "rm ../a"), [Rule::Delete]);
    }

    #[test]
    fn commands_match_their_rules() {
        use Rule::*;
        let fixture = Fixture::new();
        let rows: &[(&str, &[Rule])] = &[
            ("git commit -m \"$(cat <<'EOF'\ndon't stop (really) :)\nrm -rf ~/x\nEOF\n)\" && git push --force", &[Push]),
            ("git commit -m \"$(cat <<'EOF'\ndon't stop (really) :)\nrm -rf ~/x\nEOF\n)\"", &[]),
            ("(cd ~ && ls) && rm -rf dist", &[]),
            ("D=$(mktemp -d) && cd \"$D\" && touch a; cd -; rm -rf \"$D\"", &[]),
            ("rm -rf \"$D\"", &[Delete]),
            ("D=~; rm -rf \"$D\"", &[Delete]),
            ("if true; then rm ~/a; elif false; then git push -f; else git reset --hard; fi", &[Delete, Push, Discard]),
            ("while false; do rm ~/a; done", &[Delete]),
            ("until true; do rm ~/a; done", &[Delete]),
            ("case x in x) rm ~/a;; y) git push -f;; esac", &[Delete, Push]),
            ("(cd ~; case x in x) rm a;; esac); rm dist", &[Delete]),
            ("case x in x) case y in y) rm ~/a;; esac;; esac", &[Delete]),
            ("if true; then D=dist; fi; rm $D", &[]),
            ("D=dist; echo $(D=~); rm $D", &[]),
            ("HOME=dist; rm $HOME", &[]),
            ("echo $(cd ~); rm dist", &[]),
            ("(D=~); rm $D", &[Delete]),
            ("D=dist; (D=~); rm $D", &[]),
            ("export D=dist; rm $D", &[]),
            ("local D=dist; rm $D", &[]),
            ("D=dist true; rm $D", &[Delete]),
            ("cd ..; rm $PWD/web/dist", &[]),
            ("rm $TMPDIR/a", &[]),
            ("D=$(mktemp); rm $D", &[]),
            ("popd; rm dist", &[Delete]),
            ("builtin command rm ~/a", &[Delete]),
            ("doas -u root rm ~/a", &[Delete]),
            ("timeout -s TERM -k 2 5 nice -n 3 exec -a x rm ~/a", &[Delete]),
            ("cat <<< 'rm ~/a'; git push -f", &[Push]),
            ("echo $((1 + (2))); git push -f", &[Push]),
            ("echo $((rm ~/a)); git push -f", &[Push]),
            ("git push -f; bash -c \"'unclosed\"", &[Push]),
            ("bash -c \"'unclosed\"; git push -f", &[Push]),
            ("echo $(bash -c \"'unclosed\"); git push -f", &[Push]),
            ("diskutil apfs deleteVolume disk4", &[Disk]),
            ("diskutil apfs eraseVolume disk4", &[Disk]),
            ("diskutil secureErase 0 disk4", &[Disk]),
            ("diskutil reformat disk4", &[Disk]),
            ("git clean -fn", &[]),
            ("git clean -f --dry-run", &[]),
            ("rm dist 2>/dev/null", &[]),
            ("rm dist 2>&1", &[]),
            ("2>/dev/null", &[]),
            ("2>&1", &[]),
            ("cat <<< text && rm ~/a", &[Delete]),
            ("git push -f; echo $(rm 'unclosed)", &[Push]),
            ("TMPDIR=~; rm $TMPDIR/a", &[Delete]),
            ("D=$(mktemp /outside/XXXXXX); rm $D", &[]),
            ("T=$(mktemp -d /tmp/x.XXXX)\nrm -rf \"$T\"/a", &[]),
            ("rm -rf packages/*/out", &[]),
            ("rm -rf <temps>/name-*", &[]),
            ("rm -rf <temps>/{a,b}", &[Delete]),
            ("rm -rf <temps>/x/{a,b}", &[]),
            ("rm -rf <temps>/*", &[Delete]),
            ("rm -rf ~/*/x", &[Delete]),
            ("rm -rf */../../../x", &[Delete]),
            ("rm -rf {a,~/b}", &[Delete]),
            ("rm -rf ../.g*", &[Delete]),
            ("for f in a b; do rm \"$f\"; done", &[]),
            ("for f in *.log; do rm \"$f\"; done", &[]),
            ("for f in a ~/b; do rm \"$f\"; done", &[Delete]),
            ("for f in $(ls); do rm \"$f\"; done", &[Delete]),
            ("git checkout -bfix", &[]),
            ("git checkout -qf main", &[Discard]),
            ("A=dist D=$A; rm $D", &[]),
            ("export A=dist D=$A; rm $D", &[]),
            ("npm run build 2>&1 | tail -5", &[]),
            ("find . -name '*.tmp' -delete", &[]),
            ("rm -rf ./target/debug && cargo build", &[]),
            ("git log --oneline -f", &[]),
            ("git commit -am \"fix: git reset --hard is gone; rm ~/x\"", &[]),
            ("printf '%s\\n' 'sudo rm -rf ~'", &[]),
            ("git push origin feature-force", &[]),
            ("git push --follow-tags", &[]),
            ("git push --no-force origin x", &[]),
            ("git clean -dn", &[]),
            ("(cd .. && rm -rf web/dist)", &[]),
            ("python3 -c 'print(\"rm -rf ~\")'", &[]),
            ("git stash pop", &[]),
            ("git reset HEAD a.txt", &[]),
            ("ls > out.txt # rm -rf ~", &[]),
            ("rm -- -f", &[]),
            ("rm -rf .", &[]),
            ("(cd ~ && rm -rf a)", &[Delete]),
            ("if true; then rm -rf ~/a; fi", &[Delete]),
            ("for f in a; do rm ~/\"$f\"; done", &[Delete]),
            ("{ rm ~/a; }", &[Delete]),
            ("! rm ~/a", &[Delete]),
            ("\\rm -rf ~/a", &[Delete]),
            ("'rm' -rf ~/a", &[Delete]),
            ("rm -rf \"$HOME/a\"", &[Delete]),
            ("rm -rf ${HOME}/a", &[Delete]),
            ("pushd ~ && rm -rf a", &[Delete]),
            ("echo $(rm ~/a)", &[Delete]),
            ("sudo -u root rm /etc/hosts", &[Delete]),
            ("nice -n 5 rm ~/a", &[Delete]),
            ("timeout 5 rm ~/a", &[Delete]),
            ("exec rm ~/a", &[Delete]),
            ("sh -ec 'rm ~/a'", &[Delete]),
            ("rm -rf ../../repo/", &[Delete]),
            ("rm -rf ~", &[Delete]),
            ("rm -rf ~/*", &[Delete]),
            ("git push origin main --force", &[Push]),
            ("git   push   --force", &[Push]),
            ("GIT_SSH=x git push -f", &[Push]),
            ("git push --force-if-includes --force-with-lease", &[Push]),
            ("git --no-pager push --force", &[Push]),
            ("git checkout HEAD -- a", &[Discard]),
            ("git checkout HEAD~1 .", &[Discard]),
            ("git clean --force -d", &[Discard]),
            ("git reset --hard origin/main", &[Discard]),
            ("git restore .", &[Discard]),
            ("sudo dd if=x.iso of=/dev/rdisk4 bs=1m", &[Disk]),
            ("diskutil apfs deleteContainer disk4", &[Disk]),
            ("rm -rf node_modules dist", &[]),
            ("rm ../README.md", &[]),
            ("cd .. && rm -rf web/dist", &[]),
            ("rm -rf <temps>/x", &[]),
            ("echo \"rm -rf /\"", &[]),
            ("git commit -m \"git push --force\"", &[]),
            ("grep -r 'rm -rf ~' .", &[]),
            ("cat > a.md <<'EOF'\nrm -rf /\nEOF\n", &[]),
            ("git push", &[]),
            ("git push -u origin main", &[]),
            ("git reset --soft HEAD~1", &[]),
            ("git restore --staged a", &[]),
            ("git checkout main", &[]),
            ("git checkout -b x", &[]),
            ("git clean -n", &[]),
            ("git stash", &[]),
            ("dd if=a of=b", &[]),
            ("echo x > /dev/null", &[]),
            ("diskutil list", &[]),
            ("rm ~/notes.txt", &[Delete]),
            ("rm -rf ../..", &[Delete]),
            ("rm -rf ..", &[Delete]),
            ("rm -rf ../.git", &[Delete]),
            ("rm -rf <temps>", &[Delete]),
            ("rm -rf $DIR", &[Delete]),
            ("rm -rf \"$(pwd)/x\"", &[]),
            ("cd / && rm -rf tmpx", &[Delete]),
            ("/bin/rm -rf ~/a", &[Delete]),
            ("sudo rm /etc/hosts", &[Delete]),
            ("env A=1 rm ~/a", &[Delete]),
            ("bash -c 'rm -rf ~/a'", &[Delete]),
            ("bash <<'EOF'\nrm -rf ~/a\nEOF\n", &[Delete]),
            ("find ~ -name x -delete", &[Delete]),
            ("find / -exec rm {} \\;", &[Delete]),
            ("ls | xargs rm", &[Delete]),
            ("true; rm ~/a", &[Delete]),
            ("rm link/a", &[Delete]),
            ("git push --force", &[Push]),
            ("git push -f origin x", &[Push]),
            ("git push -uf origin x", &[Push]),
            ("git push --force-with-lease=x", &[Push]),
            ("git push --mirror", &[Push]),
            ("git push origin +main", &[Push]),
            ("git -C /x push -f", &[Push]),
            ("git -c a=b push --force", &[Push]),
            ("git reset --hard", &[Discard]),
            ("git clean -fd", &[Discard]),
            ("git clean -xdf", &[Discard]),
            ("git checkout -f", &[Discard]),
            ("git checkout -- a", &[Discard]),
            ("git checkout .", &[Discard]),
            ("git restore a", &[Discard]),
            ("git restore --staged --worktree a", &[Discard]),
            ("git switch --discard-changes x", &[Discard]),
            ("git switch -f x", &[Discard]),
            ("git stash drop", &[Discard]),
            ("git stash clear", &[Discard]),
            ("mkfs.ext4 /dev/sdb1", &[Disk]),
            ("newfs_apfs /dev/disk4", &[Disk]),
            ("diskutil eraseDisk APFS X disk4", &[Disk]),
            ("diskutil partitionDisk disk4 1 GPT APFS X 0", &[Disk]),
            ("dd if=a of=/dev/disk4", &[Disk]),
            ("cat a > /dev/rdisk4", &[Disk]),
            ("git push -f && rm ~/a", &[Delete, Push]),
        ];
        for (command, expected) in rows {
            assert_eq!(fixture.check(command), *expected, "{command}");
        }
    }

    #[test]
    fn expansions_wrappers_and_folders() {
        use Rule::*;
        let fixture = Fixture::new();
        for (command, expected) in [
            ("rm $HOME/notes.txt", vec![Delete]),
            ("rm ${HOME}/repo/web/dist", vec![]),
            ("rm '$DIR'", vec![]),
            ("rm *.log", vec![]),
            ("cd ..; rm *.log", vec![]),
            ("rm */cache", vec![]),
            ("rm *\"/cache\"", vec![]),
            ("rm ../.git/config", vec![Delete]),
            ("rm link", vec![]),
            ("command nohup time env A=1 /bin/rm ~/a", vec![Delete]),
            ("rtk git push --force origin topic", vec![Push]),
            ("rtk proxy git restore a", vec![Discard]),
            ("rtk -v err rm -rf ~/a", vec![Delete]),
            ("rtk git push origin topic", vec![]),
            ("rtk proxy git status", vec![]),
            ("rtk read proxy", vec![]),
            ("rtk err 'git push --force'", vec![Push]),
            ("rtk err 'A=1 git push --force'", vec![Push]),
            ("rtk proxy 'git push --force' 2>&1", vec![Push]),
            ("rtk proxy >log 'git push --force'", vec![Push]),
            ("rtk err 'A=1; git push --force' 2>&1", vec![Push]),
            ("rtk err 'git push --force; ls bin/eval'", vec![Push]),
            ("rtk err 'git push --force' > \"it's\"", vec![Push]),
            ("echo 'git push --force' | rtk proxy sh", vec![Push]),
            ("rtk err bash <<< 'git push --force'", vec![Push]),
            ("rtk err bash <<'E'\ngit push --force\nE\n", vec![Push]),
            ("rtk err 'git push' 2>&1", vec![]),
            ("rtk err 'git push --force; ls /bin/sh'", vec![Push]),
            ("rtk test 'git reset --hard; ls x/cd'", vec![Discard]),
            ("rtk err 'git push -f; ls /usr/bin/env'", vec![Push]),
            ("rtk err git 'push --force'", vec![Push]),
            ("rtk err 'true;git' push --force", vec![Push]),
            ("rtk proxy echo 'a; git push --force'", vec![]),
            ("A=/usr/bin/env cd /; rm etc/hosts", vec![Delete]),
            (">/tmp/env cd /; rm etc/hosts", vec![Delete]),
            ("rtk test 'cd /; rm etc/hosts'", vec![Delete]),
            ("rtk run -c 'git reset --hard'", vec![Discard]),
            ("rtk run git reset --hard", vec![Discard]),
            ("rtk proxy 'git restore a'", vec![Discard]),
            ("rtk err 'echo \"git push --force\"'", vec![]),
            ("rtk git commit -m 'git push --force'", vec![]),
            ("sudo cd web/dist; rm ../../../a", vec![Delete]),
            ("rtk cd /; rm web/dist", vec![]),
            ("command cd /; rm etc/hosts", vec![Delete]),
            ("sudo -u root rm ~/a", vec![Delete]),
            ("A=1 rm ~/a", vec![Delete]),
            ("eval 'git push -f'", vec![Push]),
            ("echo $(git push -f)", vec![Push]),
            ("echo `git reset --hard`", vec![Discard]),
            ("echo '$(git push -f)'", vec![]),
            ("cd ..; echo $(rm web/dist)", vec![]),
            ("cd /; echo $(rm etc/hosts)", vec![Delete]),
            ("cd $DIR; rm tmp/a", vec![Delete]),
            ("cd $DIR; rm <temps>/a", vec![]),
            ("rm > a.log ~/a", vec![Delete]),
            ("git restore -S a", vec![]),
            ("git restore -SW a", vec![Discard]),
            ("rmdir ~/a", vec![Delete]),
            ("unlink ~/a", vec![Delete]),
            ("shred -n 2 ~/a", vec![Delete]),
            (
                "rm dist || git push -f | git reset --hard & rm ~/a",
                vec![Delete, Push, Discard],
            ),
            ("git push -f; git push -f", vec![Push]),
            ("cat <<'EOF'\ngit push -f\nEOF\ngit push", vec![]),
            ("sh <<-'EOF'\n\tgit push -f\n\tEOF\n", vec![Push]),
            ("rm ~/a # ignored\0", vec![]),
        ] {
            assert_eq!(fixture.check(command), expected, "{command}");
        }
        assert_eq!(
            matches("rm ../a", &fixture.home, &fixture.home, &fixture.temps),
            vec![Delete]
        );
    }

    #[test]
    fn nesting_and_character_boundaries_are_bounded() {
        let fixture = Fixture::new();
        let mut script = "git push -f".to_owned();
        for _ in 0..4 {
            script = format!("eval {script:?}");
        }
        assert_eq!(fixture.check(&script), vec![Rule::Push]);
        script = format!("eval {script:?}");
        assert!(fixture.check(&script).is_empty());
        let command = format!("{}é; git push -f", "a".repeat(65535));
        assert!(fixture.check(&command).is_empty());
        assert!(fixture.check(&"(".repeat(64 * 1024)).is_empty());
        assert_eq!(
            fixture.check(&format!(
                "{}true{}; git push -f",
                "(".repeat(5),
                ")".repeat(5)
            )),
            vec![Rule::Push]
        );
        for ch in ['\'', '"', '$', '`', '\\', '(', ')', '\0', 'é', ';'] {
            let command = ch.to_string().repeat(1000);
            let _ = fixture.check(&command);
        }
    }

    #[test]
    fn an_unreadable_command_matches_nothing() {
        let fixture = Fixture::new();
        for command in ["rm 'unclosed", "echo $(rm ~/a", "rm ~/a\0"] {
            assert!(fixture.check(command).is_empty(), "{command:?}");
        }
    }

    #[test]
    fn a_huge_command_is_quick() {
        let fixture = Fixture::new();
        let command = "a;".repeat(512 * 1024);
        let start = Instant::now();
        assert!(fixture.check(&command).is_empty());
        assert!(start.elapsed().as_secs_f32() < 1.0);
    }
}
