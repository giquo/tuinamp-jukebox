# Tab completion for tuinamp in bash. In ~/.bashrc:
#   source <(tuinamp completions bash)
_tuinamp() {
    local cur=${COMP_WORDS[COMP_CWORD]} name IFS=$'\n'
    COMPREPLY=()
    if ((COMP_CWORD == 1)); then
        COMPREPLY=($(compgen -W $'scan\nimport\nexport\nctl\nupdate\ncompletions\n--help\n--version\n--keys\n--theme\n--glyphs' -- "$cur"))
        return
    fi
    case ${COMP_WORDS[1]} in
        export)
            # What's typed, without the quoting.
            cur=${cur//\\/}
            cur=${cur#[\"\']}
            for name in $(command tuinamp export 2>/dev/null); do
                [[ $name == "$cur"* ]] && COMPREPLY+=("$name")
            done
            # Spaces and the like in a name are escaped, as in a file's.
            compopt -o filenames 2>/dev/null
            ;;
        ctl) COMPREPLY=($(compgen -W $'play-pause\nplay\npause\nstop\nnext\nprev' -- "$cur")) ;;
    esac
}
# Anything else is a file or a folder.
complete -o bashdefault -o default -F _tuinamp tuinamp
