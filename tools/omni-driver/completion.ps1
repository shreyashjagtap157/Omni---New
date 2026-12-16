# Omni driver shell completion for PowerShell
# Usage:
#   1. Save this file as omni-driver-completion.ps1
#   2. Add the following to your PowerShell profile ($PROFILE):
#      . "C:\path\to\omni-driver-completion.ps1"
#   3. Or source it directly: . ./omni-driver-completion.ps1

using namespace System.Management.Automation

Register-ArgumentCompleter -CommandName omni-driver -ScriptBlock {
    param($wordToComplete, $commandAst, $cursorPosition)

    $completions = @()

    # Main subcommands and options.
    # This list must match the options the driver actually accepts. The
    # `completion_parity` integration test in compiler/omni-driver derives this
    # list from the driver's own --help output and fails if the two disagree,
    # so a new driver option cannot be added without updating this file.
    $mainOptions = @(
        "--help", "-h",
        "--run", "--native", "--source-bytes",
        "-o", "--output", "-O", "--opt-level"
    )

    # If no word yet or starting with -, show main options
    if ($wordToComplete -eq '' -or $wordToComplete.StartsWith('-')) {
        foreach ($opt in $mainOptions) {
            if ($opt.StartsWith($wordToComplete)) {
                $completions += [System.Management.Automation.CompletionResult]::new($opt, $opt, [System.Management.Automation.CommandCompletionType]::ParameterValue, $opt)
            }
        }
    }

    $completions
}
