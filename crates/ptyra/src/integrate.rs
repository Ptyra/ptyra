//! Local shell hooks. The user's rc files are sourced, not edited.

use std::fs;
use std::path::{Path, PathBuf};

use portable_pty::CommandBuilder;

const ZSHENV: &str = r#"
if [[ -z ${PTYRA_SKIP_USER_RC} && -f ${PTYRA_USER_ZDOT}/.zshenv ]]; then
  source ${PTYRA_USER_ZDOT}/.zshenv
fi
"#;

/// zsh hooks (M34). `D` runs first, before other precmd hooks change `$?`. The marks
/// go into PS1 last, so a prompt zsh redraws after SIGWINCH sends `A` again.
/// A theme can append its own precmd after these hooks and replace PS1 there
/// (powerlevel10k's `_p9k_precmd` does). The mark wraps that function so the
/// prompt zsh prints still carries `A` and `B`, and the editor opens again.
const ZSH_HOOKS: &str = r#"
typeset -g __term_nonce=${PTYRA_NONCE-}
unset PTYRA_NONCE
typeset -g __ptyra_prompt=${PTYRA_PROMPT-}
unset PTYRA_PROMPT
typeset -gi __ptyra_ec=0
typeset -gi __ptyra_started=-1
if [[ -n $__ptyra_prompt ]]; then
  (( $+functions[prompt_powerlevel9k_teardown] )) && prompt_powerlevel9k_teardown
fi
__ptyra_duration() {
  local -i sec=$1
  if (( sec >= 3600 )); then
    print -r -- "$(( sec / 3600 ))h $(( (sec % 3600) / 60 ))m"
  elif (( sec >= 60 )); then
    print -r -- "$(( sec / 60 ))m $(( sec % 60 ))s"
  else
    print -r -- "${sec}s"
  fi
}
# Once per prompt. psvar text is printed as it is, so a branch name never runs.
__ptyra_read_items() {
  local items=${__ptyra_prompt#*:} branch= duration=
  if [[ $items == *branch* ]] && (( $+commands[git] )); then
    branch=$(command git symbolic-ref --quiet --short HEAD 2>/dev/null) ||
      branch=$(command git rev-parse --short HEAD 2>/dev/null) || branch=
  fi
  if [[ $items == *duration* ]] && (( __ptyra_started >= 0 )); then
    local -i elapsed=$(( SECONDS - __ptyra_started ))
    (( elapsed >= 3 )) && duration=$(__ptyra_duration $elapsed)
  fi
  __ptyra_started=-1
  psvar[1]=$branch
  psvar[2]=$duration
}
__ptyra_set_prompt() {
  [[ -n $__ptyra_prompt ]] || return
  local style=${__ptyra_prompt%%:*} items=${__ptyra_prompt#*:}
  local -a parts
  [[ $items == *path* ]] && parts+=$'%F{4}%~%f'
  [[ $items == *branch* && -n $psvar[1] ]] && parts+=$'%F{5}%1v%f'
  [[ $items == *time* ]] && parts+=$'%F{8}%D{%H:%M}%f'
  [[ $items == *duration* && -n $psvar[2] ]] && parts+=$'%F{8}%2v%f'
  local body=${(j:  :)parts}
  local arrow=%F{2}
  (( __ptyra_ec )) && arrow=%F{1}
  if [[ $style == two-line ]]; then
    PROMPT="${body:+$body
}${arrow}"$'❯%f '
  else
    PROMPT="${body:+$body }${arrow}"$'❯%f '
  fi
  RPROMPT=
}
__term_precmd() {
  local ec=$?
  __ptyra_ec=$ec
  print -n "\e]133;D;${ec}\a\e]7;file://${HOST}${PWD}\a"
  [[ -z $__ptyra_prompt ]] || __ptyra_read_items
}
__term_wrap_ps1() {
  __ptyra_set_prompt
  if [[ $PS1 != *$'\e]133;A'* ]]; then
    [[ $PS1 == *[^%]% || $PS1 == % ]] && PS1=$PS1%
    # libghostty-vt clears every prompt row before reflow only with redraw=1.
    PS1=$'%{\e]133;A;redraw=1;click_events=1\a%}'"$PS1"$'%{\e]133;B\a%}'
  fi
}
__term_mark() {
  local last=${precmd_functions[-1]-}
  if [[ -n $last && $last != __term_mark && $last =~ '^[_A-Za-z][_A-Za-z0-9]*$' && ${functions[$last]-} != *__term_wrap_ps1* ]]; then
    if functions -c "$last" "__term_saved_${last}" 2>/dev/null; then
      builtin eval "function ${last}() { __term_saved_${last} \"\$@\"; __term_wrap_ps1 }"
    fi
  fi
  if [[ -n $last && $last != __term_mark ]]; then
    precmd_functions=(${precmd_functions:#__term_mark} __term_mark)
  fi
  __term_wrap_ps1
}
__term_preexec() {
  local line=${1:-$3}
  __ptyra_started=$SECONDS
  line=${line//\\/\\\\}
  line=${line//;/\\x3b}
  line=${line//$'\n'/\\x0a}
  print -rn -- $'\e]633;E;'"${line};${__term_nonce}"$'\a\e]133;C\a'
}
typeset -ga precmd_functions preexec_functions
precmd_functions=(__term_precmd ${precmd_functions:#__term_precmd} __term_mark)
preexec_functions+=(__term_preexec)
# Claude Code and Codex report their state (M57). Not when one runs itself: that is the outer one's turn.
functions claude >/dev/null 2>&1 || function claude {
  if [[ -n ${PTYRA_CLAUDE_SETTINGS-} && -z ${CLAUDECODE-} ]]; then
    command claude --settings "$PTYRA_CLAUDE_SETTINGS" "$@"
  else
    command claude "$@"
  fi
}
functions codex >/dev/null 2>&1 || function codex {
  if [[ -n ${PTYRA_CODEX_CONFIG-} && -z ${CODEX_THREAD_ID-} ]]; then
    command codex -c "$PTYRA_CODEX_CONFIG" "$@"
  else
    command codex "$@"
  fi
}
if [[ -n ${PTYRA_SUDO-} ]]; then
  sudo() { command sudo --preserve-env=TERM,TERMINFO "$@"; }
fi
"#;

/// bash hooks (M34), bash 3.2 included. The command line comes from a DEBUG trap and
/// `history 1`; when history skipped the line, `BASH_COMMAND` stands in.
const BASH_HOOKS: &str = r#"
__term_nonce=${PTYRA_NONCE-}
unset PTYRA_NONCE
__term_ready=
__term_histno=
__term_history() {
  local entry
  entry=$(HISTTIMEFORMAT= builtin history 1)
  entry=${entry#"${entry%%[![:space:]]*}"}
  __term_no=${entry%%[![:digit:]]*}
  __term_line=${entry#"$__term_no"}
  __term_line=${__term_line#\*}
  __term_line=${__term_line#"${__term_line%%[![:space:]]*}"}
}
__term_precmd() {
  local ec=$?
  printf '\033]133;D;%s\007\033]7;file://%s%s\007' "$ec" "${HOSTNAME}" "${PWD}"
}
# `A` is printed once per prompt, not put in PS1: `A` starts a fresh line, and bash
# redraws only the last prompt line after a resize, from mid-row. Inside PS1 each
# prompt line is marked with `133;P` instead, as Ghostty's bash integration does.
__term_mark() {
  case $PS1 in
  *'133;P;k=i'*) ;;
  *)
    PS1=${PS1//\\n/\\n\\[\\e]133;P;k=s\\a\\]}
    PS1='\[\e]133;P;k=i\a\]'"$PS1"'\[\e]133;B\a\]'
    ;;
  esac
  printf '\033]133;A;redraw=last;click_events=1\007'
  __term_history
  __term_histno=$__term_no
  __term_ready=1
}
__term_preexec() {
  [[ -n $__term_ready ]] || return 0
  [[ -n ${COMP_LINE-} ]] && return 0
  case $BASH_COMMAND in __term_*) return 0 ;; esac
  __term_ready=
  local line
  __term_history
  if [[ -n $__term_no && $__term_no != "$__term_histno" ]]; then
    line=$__term_line
  else
    line=$BASH_COMMAND
  fi
  line=${line//\\/\\\\}
  line=${line//;/\\x3b}
  line=${line//$'\n'/\\x0a}
  printf '\033]633;E;%s;%s\007\033]133;C\007' "$line" "$__term_nonce"
}
PROMPT_COMMAND="__term_precmd${PROMPT_COMMAND:+;$PROMPT_COMMAND};__term_mark"
if [[ -z $(trap -p DEBUG) ]]; then
  trap '__term_preexec' DEBUG
fi
# Claude Code and Codex report their state (M57). Not when one runs itself: that is the outer one's turn.
declare -F claude >/dev/null 2>&1 || function claude {
  if [[ -n ${PTYRA_CLAUDE_SETTINGS-} && -z ${CLAUDECODE-} ]]; then
    command claude --settings "$PTYRA_CLAUDE_SETTINGS" "$@"
  else
    command claude "$@"
  fi
}
declare -F codex >/dev/null 2>&1 || function codex {
  if [[ -n ${PTYRA_CODEX_CONFIG-} && -z ${CODEX_THREAD_ID-} ]]; then
    command codex -c "$PTYRA_CODEX_CONFIG" "$@"
  else
    command codex "$@"
  fi
}
if [[ -n ${PTYRA_SUDO-} ]]; then
  sudo() { command sudo --preserve-env=TERM,TERMINFO "$@"; }
fi
"#;

/// Instant prompt draws from a cache before `.zshrc` finishes. Off for this shell
/// only, and not exported, so iTerm's cache file is left alone (M63).
const ZSH_BEFORE: &str = r#"
if [[ -n ${PTYRA_PROMPT-} ]]; then
  typeset -g POWERLEVEL9K_INSTANT_PROMPT=off
fi
"#;

const ZSHRC_PASS: &str = r#"
if [[ -z ${PTYRA_SKIP_USER_RC} && -f ${PTYRA_USER_ZDOT}/.zshrc ]]; then
  source ${PTYRA_USER_ZDOT}/.zshrc
fi
"#;

const BASHRC_PASS: &str = r#"
if [[ -z ${PTYRA_SKIP_USER_RC} && -f ${HOME}/.bashrc ]]; then
  source ${HOME}/.bashrc
fi
"#;

/// fish hooks (M34), sourced by `--init-command` after the user's config.
const FISH_HOOKS: &str = r#"
set -g __term_nonce "$PTYRA_NONCE"
set -e PTYRA_NONCE
functions -q fish_prompt; and functions -c fish_prompt __term_user_prompt
function fish_prompt
    printf '\e]133;A;click_events=1\a'
    __term_user_prompt
    printf '\e]133;B\a'
end
function __term_cwd --on-event fish_prompt
    printf '\e]7;file://%s%s\a' (hostname) "$PWD"
end
function __term_preexec --on-event fish_preexec
    set -l line (string replace -a '\\' '\\\\' -- $argv[1] | string replace -a ';' '\\x3b' | string join '\\x0a')
    printf '\e]633;E;%s;%s\a\e]133;C\a' "$line" "$__term_nonce"
end
function __term_postexec --on-event fish_postexec
    printf '\e]133;D;%s\a' $status
end
if not functions -q claude
    function claude --wraps claude
        command claude --settings "$PTYRA_CLAUDE_SETTINGS" $argv
    end
end
if not functions -q codex
    function codex --wraps codex
        command codex -c "$PTYRA_CODEX_CONFIG" $argv
    end
end
if set -q PTYRA_SUDO
    function sudo --wraps sudo
        command sudo --preserve-env=TERM,TERMINFO $argv
    end
end
"#;

/// nushell hooks (M34). Nushell's own OSC 133 and OSC 7 do the prompt. Its OSC 633
/// reports the command line after `D`, so it is off and this hook reports it.
const NU_HOOKS: &str = r#"
let __term_nonce = ($env.PTYRA_NONCE? | default "")
hide-env -i PTYRA_NONCE
$env.config.shell_integration.osc133 = true
$env.config.shell_integration.osc633 = false
$env.config.shell_integration.osc7 = true
$env.config.hooks.pre_execution = ($env.config.hooks.pre_execution? | default [] | append {||
  let line = (commandline | str replace -a '\' '\\' | str replace -a ';' '\x3b' | str replace -a "\n" '\x0a')
  print -n $"\e]633;E;($line);($__term_nonce)\a"
})
def --wrapped claude [...rest] {
  ^claude --settings ($env.PTYRA_CLAUDE_SETTINGS? | default "{}") ...$rest
}
def --wrapped codex [...rest] {
  ^codex -c ($env.PTYRA_CODEX_CONFIG? | default "hooks={}") ...$rest
}
"#;

/// elvish rc (M34), given with `-rc`. It evaluates the user's `rc.elv` and adds its
/// names to the REPL, then adds the hooks.
const ELVISH_RC: &str = r#"
use str
use platform
if (not (has-env PTYRA_SKIP_USER_RC)) {
  var rc = (if (has-env XDG_CONFIG_HOME) { put $E:XDG_CONFIG_HOME/elvish/rc.elv } else { put ~/.config/elvish/rc.elv })
  if ?(test -f $rc) {
    eval (slurp < $rc) &on-end={|ns| edit:add-vars (each {|k| put [$k $ns[$k]] } [(keys $ns)] | make-map) }
  }
}
var __term-nonce = (if (has-env PTYRA_NONCE) { put $E:PTYRA_NONCE } else { put '' })
unset-env PTYRA_NONCE
set edit:before-readline = [$@edit:before-readline {
  printf "\e]7;file://%s%s\a\e]133;A;click_events=1\a\e]133;B\a" (platform:hostname) $pwd
}]
set edit:after-readline = [$@edit:after-readline {|line|
  var esc = (str:replace "\\" "\\\\" $line | str:replace ";" "\\x3b" (one) | str:replace "\n" "\\x0a" (one))
  printf "\e]633;E;%s;%s\a\e]133;C\a" $esc $__term-nonce
}]
set edit:after-command = [$@edit:after-command {|info|
  var ec = 0
  if (not-eq $info[error] $nil) {
    set ec = 1
    if (has-key $info[error][reason] exit-status) { set ec = $info[error][reason][exit-status] }
  }
  printf "\e]133;D;%s\a" $ec
}]
edit:add-var claude~ {|@rest| e:claude --settings $E:PTYRA_CLAUDE_SETTINGS $@rest }
edit:add-var codex~ {|@rest| e:codex -c $E:PTYRA_CODEX_CONFIG $@rest }
"#;

/// Hooks kept on disk for the life of the shell.
pub struct ShellHooks {
    dir: PathBuf,
}

enum Kind {
    Zsh,
    Bash,
    Fish,
    Nu,
    Elvish,
    Plain,
}

impl ShellHooks {
    pub fn installs_hooks(shell: &str) -> bool {
        !matches!(kind_of(shell), Kind::Plain)
    }

    /// A line the user can run on a remote shell. The server does not send it.
    pub fn remote_oneliner() -> &'static str {
        "printf '\\033]133;A\\007\\033]133;B\\007'"
    }

    /// Writes every shell's hooks, since panes can run different shells.
    pub fn install() -> Self {
        let dir = std::env::temp_dir().join(format!("ptyra-hooks-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("hooks dir");
        fs::write(dir.join(".zshenv"), ZSHENV).expect("zshenv");
        fs::write(
            dir.join(".zshrc"),
            format!("{ZSH_BEFORE}{ZSHRC_PASS}{ZSH_HOOKS}"),
        )
        .expect("zshrc");
        fs::write(dir.join("bashrc"), format!("{BASHRC_PASS}{BASH_HOOKS}")).expect("bashrc");
        fs::write(dir.join("hooks.fish"), FISH_HOOKS).expect("fish");
        fs::write(dir.join("hooks.nu"), NU_HOOKS).expect("nu");
        fs::write(dir.join("rc.elv"), ELVISH_RC).expect("elvish");
        Self { dir }
    }

    pub fn command(&self, shell: &str) -> CommandBuilder {
        let mut cmd = CommandBuilder::new(shell);
        cmd.env("TERM", "xterm-256color");
        let home = std::env::var("HOME").unwrap_or_else(|_| "/".to_string());
        let skip = std::env::var("PTYRA_SKIP_USER_RC").is_ok_and(|value| !value.is_empty());
        let file = |name: &str| path_str(&self.dir.join(name));
        match kind_of(shell) {
            Kind::Zsh => {
                cmd.env("ZDOTDIR", path_str(&self.dir));
                cmd.env("PTYRA_USER_ZDOT", &home);
                cmd.arg("-i");
            }
            Kind::Bash => {
                cmd.args(["--rcfile", &file("bashrc"), "-i"]);
            }
            Kind::Fish => {
                if skip {
                    cmd.arg("--no-config");
                }
                cmd.args([
                    "--init-command",
                    &format!("source {}", file("hooks.fish")),
                    "-i",
                ]);
            }
            Kind::Nu => {
                if skip {
                    cmd.arg("--no-config-file");
                }
                cmd.args(["--execute", &format!("source '{}'", file("hooks.nu"))]);
            }
            Kind::Elvish => {
                cmd.args(["-rc", &file("rc.elv")]);
            }
            Kind::Plain => {
                cmd.arg("-i");
            }
        }
        cmd
    }
}

impl Drop for ShellHooks {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

fn kind_of(shell: &str) -> Kind {
    match Path::new(shell).file_name().and_then(|name| name.to_str()) {
        Some("zsh") => Kind::Zsh,
        Some("bash") => Kind::Bash,
        Some("fish") => Kind::Fish,
        Some("nu") => Kind::Nu,
        Some("elvish") => Kind::Elvish,
        _ => Kind::Plain,
    }
}

fn path_str(path: &Path) -> String {
    path.to_str().expect("path").to_string()
}

/// Remote zsh startup files. Each sources the user's own file, as a login shell would.
const REMOTE_ZSH_PASS: &str = r#"
if [[ -z ${PTYRA_SKIP_USER_RC} && -f ${PTYRA_USER_ZDOT}/__FILE__ ]]; then
  source ${PTYRA_USER_ZDOT}/__FILE__
fi
"#;

/// Bash started with `--rcfile` is not a login shell, so this reads the login files itself.
const REMOTE_BASHRC: &str = r#"
if [[ -z ${PTYRA_SKIP_USER_RC} ]]; then
  if [[ -f ~/.bash_profile ]]; then source ~/.bash_profile
  elif [[ -f ~/.bash_login ]]; then source ~/.bash_login
  elif [[ -f ~/.profile ]]; then source ~/.profile
  fi
fi
"#;

/// The remote command for an ssh the server starts (M29). Any remote login shell runs it:
/// it hands a base64 POSIX sh script to `sh`. The script makes a private temporary
/// directory, starts zsh or bash with the hooks, and removes the directory when the shell
/// exits. Any other shell is started as a plain login shell and stays raw.
pub fn remote_command(skip_user_rc: bool, nonce: &str, report: &str) -> String {
    let mut zsh = String::new();
    for file in [".zshenv", ".zprofile", ".zshrc", ".zlogin"] {
        let mut body = REMOTE_ZSH_PASS.replace("__FILE__", file);
        if file == ".zshrc" {
            body.push_str(ZSH_HOOKS);
        }
        zsh.push_str(&format!(
            "cat > \"$d/{file}\" <<'__PTYRA__'\n{body}\n__PTYRA__\n"
        ));
    }
    let mut skip = if skip_user_rc {
        "export PTYRA_SKIP_USER_RC=1\n".to_string()
    } else {
        String::new()
    };
    // The nonce is in the bootstrap argv, so a remote program that reads the process
    // table could read it (PRD section 11).
    if nonce.chars().all(|ch| ch.is_ascii_alphanumeric()) && !nonce.is_empty() {
        skip.push_str(&format!("export PTYRA_NONCE={nonce}\n"));
    }
    if report.chars().all(|ch| ch.is_ascii_alphanumeric()) && !report.is_empty() {
        skip.push_str(&format!("export PTYRA_REPORT={report}\n"));
        for (name, value) in crate::report::agent_env() {
            skip.push_str(&format!(
                "export {name}='{}'\n",
                value.replace('\'', "'\\''")
            ));
        }
        skip.push_str("t=$(tty 2>/dev/null) && export PTYRA_TTY=\"$t\"\n");
    }
    let script = format!(
        r#"d=$(mktemp -d "${{TMPDIR:-/tmp}}/ptyra.XXXXXX") || exec "${{SHELL:-/bin/sh}}" -l
case "${{SHELL##*/}}" in
zsh|bash) ;;
*) rmdir "$d"; exec "${{SHELL:-/bin/sh}}" -l ;;
esac
trap 'rm -rf "$d"' EXIT
trap 'exit 129' HUP
trap 'exit 143' TERM
{skip}if [ "${{SHELL##*/}}" = zsh ]; then
{zsh}PTYRA_USER_ZDOT="${{ZDOTDIR:-$HOME}}" ZDOTDIR="$d" "$SHELL" -l
else
cat > "$d/bashrc" <<'__PTYRA__'
{REMOTE_BASHRC}{BASH_HOOKS}
__PTYRA__
"$SHELL" --rcfile "$d/bashrc" -i
fi
"#
    );
    format!(
        "sh -c 'eval \"$(printf %s {} | base64 -d)\"'",
        crate::base64(script.as_bytes())
    )
}
