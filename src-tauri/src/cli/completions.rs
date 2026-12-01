//! Shell completions for `cc-switch-cli` (bash, zsh, fish, PowerShell).
//!
//! Provider and project names are completed live through the hidden
//! `cc-switch-cli __complete providers <app>` / `__complete profiles`
//! commands (one name per line).

const APPS: &str = "claude claude-desktop codex gemini grokbuild opencode openclaw hermes";
const SHELLS: &str = "bash zsh fish pwsh";
const SCOPES: &str = "claude codex claude-desktop";
/// First words of [`super::spec::COMMANDS`] plus `help` (checked by a test).
pub(super) const COMMANDS: &str = "status list switch profile proxy usage budgets session mcp prompts pin events run hook statusline completions help";
const FLAGS: &str =
    "--json --yes --quiet --direct --remote --scope --dir --restore --count --ssh --ssh-cli --help --version";
const PROXY: &str = "status start stop serve";
const TOGGLE: &str = "list enable disable";
const PIN: &str = "list set remove";

fn bash() -> String {
    format!(
        r#"# bash completion for cc-switch-cli
_cc_switch_cli() {{
    local cur prev words cword
    cur="${{COMP_WORDS[COMP_CWORD]}}"
    prev="${{COMP_WORDS[COMP_CWORD-1]}}"
    local args=() w
    for w in "${{COMP_WORDS[@]:1:COMP_CWORD-1}}"; do
        case "$w" in --scope) ;; -*) ;; *) args+=("$w") ;; esac
    done
    if [ "$prev" = "--scope" ]; then COMPREPLY=($(compgen -W "{SCOPES}" -- "$cur")); return; fi
    if [[ "$cur" == -* ]]; then COMPREPLY=($(compgen -W "{FLAGS}" -- "$cur")); return; fi
    local IFS=$'\n'
    case "${{#args[@]}}:${{args[0]}}" in
        0:*) COMPREPLY=($(compgen -W "{COMMANDS}" -- "$cur")) ;;
        1:list|1:switch) COMPREPLY=($(compgen -W "$(printf '%s\n' {APPS})" -- "$cur")) ;;
        2:switch) COMPREPLY=($(compgen -W "$("${{COMP_WORDS[0]}}" __complete providers "${{args[1]}}" 2>/dev/null)" -- "$cur")) ;;
        1:profile) COMPREPLY=($(compgen -W "$(printf '%s\n' list activate)" -- "$cur")) ;;
        2:profile) [ "${{args[1]}}" = activate ] && COMPREPLY=($(compgen -W "$("${{COMP_WORDS[0]}}" __complete profiles 2>/dev/null)" -- "$cur")) ;;
        1:proxy) COMPREPLY=($(compgen -W "{PROXY}" -- "$cur")) ;;
        1:mcp|1:prompts) COMPREPLY=($(compgen -W "{TOGGLE}" -- "$cur")) ;;
        1:pin) COMPREPLY=($(compgen -W "{PIN}" -- "$cur")) ;;
        1:session) COMPREPLY=($(compgen -W "cost" -- "$cur")) ;;
        1:usage) COMPREPLY=($(compgen -W "today" -- "$cur")) ;;
        2:usage|2:prompts|3:mcp) COMPREPLY=($(compgen -W "$(printf '%s\n' {APPS})" -- "$cur")) ;;
        1:hook|1:completions) COMPREPLY=($(compgen -W "$(printf '%s\n' {SHELLS})" -- "$cur")) ;;
    esac
}}
complete -F _cc_switch_cli cc-switch-cli
"#
    )
}

fn zsh() -> String {
    format!(
        r#"#compdef cc-switch-cli
# zsh completion for cc-switch-cli
_cc_switch_cli() {{
    local -a args
    local w
    for w in "${{(@)words[2,CURRENT-1]}}"; do
        [[ "$w" == -* ]] || args+=("$w")
    done
    if [[ "${{words[CURRENT-1]}}" == --scope ]]; then compadd -- {SCOPES}; return; fi
    if [[ "$PREFIX" == -* ]]; then compadd -- {FLAGS}; return; fi
    case "${{#args}}:${{args[1]}}" in
        0:*) compadd -- {COMMANDS} ;;
        1:list|1:switch|2:usage|2:prompts|3:mcp) compadd -- {APPS} ;;
        2:switch) compadd -- ${{(f)"$(${{words[1]}} __complete providers ${{args[2]}} 2>/dev/null)"}} ;;
        1:profile) compadd -- list activate ;;
        2:profile) [[ "${{args[2]}}" == activate ]] && compadd -- ${{(f)"$(${{words[1]}} __complete profiles 2>/dev/null)"}} ;;
        1:proxy) compadd -- {PROXY} ;;
        1:mcp|1:prompts) compadd -- {TOGGLE} ;;
        1:pin) compadd -- {PIN} ;;
        1:session) compadd -- cost ;;
        1:usage) compadd -- today ;;
        1:hook|1:completions) compadd -- {SHELLS} ;;
    esac
}}
compdef _cc_switch_cli cc-switch-cli
"#
    )
}

fn fish() -> String {
    format!(
        r#"# fish completion for cc-switch-cli
function __cc_switch_cli_args
    set -l out
    for w in (commandline -opc)[2..-1]
        string match -q -- '-*' $w; or set -a out $w
    end
    printf '%s\n' $out
end
function __cc_switch_cli_at
    set -l a (__cc_switch_cli_args)
    test (count $a) -eq $argv[1]; or return 1
    test $argv[1] -eq 0; and return 0
    test "$a[1]" = "$argv[2]"
end
complete -c cc-switch-cli -f
complete -c cc-switch-cli -l json -d 'JSON output'
complete -c cc-switch-cli -s y -l yes -d 'Do not ask for confirmation'
complete -c cc-switch-cli -s q -l quiet -d 'Print only errors'
complete -c cc-switch-cli -l direct -d 'Work on the database directly'
complete -c cc-switch-cli -l remote -d 'Require the running app'
complete -c cc-switch-cli -l scope -x -a '{SCOPES}' -d 'Project scope'
complete -c cc-switch-cli -l dir -r -d 'Project folder (pin)'
complete -c cc-switch-cli -l restore -d 'Restore live configs (proxy stop)'
complete -c cc-switch-cli -l count -x -d 'Stop after N events'
complete -c cc-switch-cli -l ssh -x -d 'Run the command on HOST over ssh'
complete -c cc-switch-cli -l ssh-cli -r -d 'cc-switch-cli path on the remote host'
complete -c cc-switch-cli -s h -l help -d 'Show help'
complete -c cc-switch-cli -s V -l version -d 'Show the version'
complete -c cc-switch-cli -n '__cc_switch_cli_at 0' -a '{COMMANDS}'
complete -c cc-switch-cli -n '__cc_switch_cli_at 1 list; or __cc_switch_cli_at 1 switch; or __cc_switch_cli_at 2 usage; or __cc_switch_cli_at 2 prompts; or __cc_switch_cli_at 3 mcp' -a '{APPS}'
complete -c cc-switch-cli -n '__cc_switch_cli_at 2 switch' -a '(cc-switch-cli __complete providers (__cc_switch_cli_args)[2] 2>/dev/null)'
complete -c cc-switch-cli -n '__cc_switch_cli_at 1 profile' -a 'list activate'
complete -c cc-switch-cli -n '__cc_switch_cli_at 2 profile' -a '(cc-switch-cli __complete profiles 2>/dev/null)'
complete -c cc-switch-cli -n '__cc_switch_cli_at 1 proxy' -a '{PROXY}'
complete -c cc-switch-cli -n '__cc_switch_cli_at 1 mcp; or __cc_switch_cli_at 1 prompts' -a '{TOGGLE}'
complete -c cc-switch-cli -n '__cc_switch_cli_at 1 pin' -a '{PIN}'
complete -c cc-switch-cli -n '__cc_switch_cli_at 1 session' -a 'cost'
complete -c cc-switch-cli -n '__cc_switch_cli_at 1 usage' -a 'today'
complete -c cc-switch-cli -n '__cc_switch_cli_at 1 hook; or __cc_switch_cli_at 1 completions' -a '{SHELLS}'
"#
    )
}

fn pwsh() -> String {
    let quote = |list: &str| {
        list.split(' ')
            .map(|w| format!("'{w}'"))
            .collect::<Vec<_>>()
            .join(", ")
    };
    format!(
        r#"# PowerShell completion for cc-switch-cli
Register-ArgumentCompleter -Native -CommandName cc-switch-cli, cc-switch-cli.exe -ScriptBlock {{
    param($wordToComplete, $commandAst, $cursorPosition)
    $words = @($commandAst.CommandElements | Select-Object -Skip 1 | ForEach-Object {{ $_.ToString() }})
    if ($wordToComplete) {{ $words = @($words | Select-Object -SkipLast 1) }}
    $prev = if ($words.Count) {{ $words[-1] }} else {{ '' }}
    $rest = @($words | Where-Object {{ -not $_.StartsWith('-') }})
    $exe = $commandAst.CommandElements[0].ToString()
    $candidates = if ($prev -eq '--scope') {{ @({scopes}) }}
    elseif ($wordToComplete.StartsWith('-')) {{ @({flags}) }}
    else {{
        switch ("$($rest.Count):$($rest[0])") {{
            {{ $_ -like '0:*' }} {{ @({commands}); break }}
            {{ $_ -in '1:list', '1:switch', '2:usage', '2:prompts', '3:mcp' }} {{ @({apps}); break }}
            '2:switch' {{ @(& $exe __complete providers $rest[1] 2>$null); break }}
            '1:profile' {{ @('list', 'activate'); break }}
            '2:profile' {{ if ($rest[1] -eq 'activate') {{ @(& $exe __complete profiles 2>$null) }}; break }}
            '1:proxy' {{ @({proxy}); break }}
            {{ $_ -in '1:mcp', '1:prompts' }} {{ @({toggle}); break }}
            '1:pin' {{ @({pin}); break }}
            '1:session' {{ @('cost'); break }}
            '1:usage' {{ @('today'); break }}
            {{ $_ -in '1:hook', '1:completions' }} {{ @({shells}); break }}
            default {{ @() }}
        }}
    }}
    $candidates | Where-Object {{ $_ -like "$wordToComplete*" }} | ForEach-Object {{
        $text = if ($_ -match '\s') {{ "'$_'" }} else {{ $_ }}
        [System.Management.Automation.CompletionResult]::new($text, $_, 'ParameterValue', $_)
    }}
}}
"#,
        scopes = quote(SCOPES),
        flags = quote(FLAGS),
        commands = quote(COMMANDS),
        apps = quote(APPS),
        shells = quote(SHELLS),
        proxy = quote(PROXY),
        toggle = quote(TOGGLE),
        pin = quote(PIN),
    )
}

/// Completion script for `shell`, or `None` when unsupported.
pub fn script(shell: &str) -> Option<String> {
    match shell.trim().to_ascii_lowercase().as_str() {
        "bash" => Some(bash()),
        "zsh" => Some(zsh()),
        "fish" => Some(fish()),
        "pwsh" | "powershell" => Some(pwsh()),
        _ => None,
    }
}
