# What PowerShell tells Overterm: where a prompt, what is typed at it and a
# command's output begin and how it ended (OSC 133), the folder (OSC 7), the
# title, and the cursor at the prompt. Written from PowerShell's documentation
# and the sequences' own descriptions, for Windows PowerShell 5.1 and
# PowerShell 7. Everything here begins with __overterm.
#
# It is run once the person's profile was, and goes around their own prompt and
# PSReadLine's reader. No error may be thrown and caught: each would stay in
# their $Error. Nor may anything ask for a variable that isn't there: their
# strict mode holds here too. A cmdlet is named with its module, but for
# Microsoft.PowerShell.Core's: one that isn't loaded yet is looked for in every
# module there is, which takes seconds where there are hundreds.

if ([Console]::IsOutputRedirected) { return }

$global:__overterm = @{
    Features = ([string][Environment]::GetEnvironmentVariable('OVERTERM_SHELL_FEATURES')) -split ','
    # A command was started and its end not told yet.
    Running = $false
    # The newest error there was before it.
    Error = $null
    # A prompt is being made: one of theirs may call ours, and ours theirs.
    Within = $false
}
# `$null` alone arrives as an empty text, which from PowerShell 7.5 on is a value
# like any other and no longer takes the variable away.
[Environment]::SetEnvironmentVariable('OVERTERM_SHELL_FEATURES', [NullString]::Value)

function global:__overterm_newest_error {
    if ($global:Error.Count -gt 0) { $global:Error[0] } else { $null }
}

# How the command ended. PowerShell knows only whether; a program's code is
# from whichever ran last, which need not be this command.
function global:__overterm_code([bool] $ok) {
    if ($ok) { return 0 }
    $newest = __overterm_newest_error
    if ($null -ne $newest -and
        -not [object]::ReferenceEquals($newest, $global:__overterm.Error)) { return 1 }
    $code = $ExecutionContext.SessionState.PSVariable.GetValue('global:LASTEXITCODE')
    if ($code -is [int] -and $code -ne 0) { $code } else { 1 }
}

# As a part of a URL. Half a character, which a file's name may have, is left
# out: it has no code, and Windows PowerShell throws at it.
function global:__overterm_url([string] $text) {
    $halves = '[\uD800-\uDBFF](?![\uDC00-\uDFFF])|(?<![\uD800-\uDBFF])[\uDC00-\uDFFF]'
    [Uri]::EscapeDataString(($text -replace $halves, ''))
}

function global:__overterm_folder {
    $here = $ExecutionContext.SessionState.Path.CurrentLocation
    # The registry has folders as well.
    if ($here.Provider.Name -ne 'FileSystem') { return '' }
    $path = __overterm_url $here.ProviderPath.Replace('\', '/')
    $path = $path.Replace('%2F', '/').Replace('%3A', ':')
    if (-not $path.StartsWith('/')) { $path = "/$path" }
    "$([char]27)]7;file://$([Environment]::MachineName)$path$([char]7)"
}

function global:__overterm_title([string] $title) {
    if ($global:__overterm.Features -contains 'title') {
        $title = $title -replace '\p{C}+', ' '
        $Host.UI.RawUI.WindowTitle = $title.Substring(0, [Math]::Min($title.Length, 256))
    }
}

function global:__overterm_wrap_prompt {
    $theirs = $function:prompt
    $function:global:prompt = {
        $ok = $?
        $state = $global:__overterm
        if ($state.Within) { return & $theirs }
        $state.Within = $true
        $escape = [string][char]27
        $end = [string][char]7
        $said = ''
        if ($state.Running) {
            $state.Running = $false
            # The last part takes the keyboard back from a program that asked
            # for keys in Kitty's way and died.
            $said = "$escape]133;D;$(__overterm_code $ok)$end$escape[=0u"
        }
        $said += "$(__overterm_folder)$escape]133;A;cl=line$end"
        if ($state.Features -contains 'cursor:blink') { $said += "$escape[5 q" }
        elseif ($state.Features -contains 'cursor') { $said += "$escape[6 q" }
        # Now, and not with the text: theirs may write by itself.
        [Console]::Write($said)
        __overterm_title $ExecutionContext.SessionState.Path.CurrentLocation.Path
        try {
            # Theirs finds in `$?` what it would have.
            if (-not $ok) { Microsoft.PowerShell.Utility\Write-Error 'failed' -ErrorAction Ignore }
            $text = & $theirs
        } finally {
            $state.Within = $false
        }
        # PowerShell shows the first of what a prompt gives, and this for none.
        $text = [string](@($text) + '')[0]
        if ($text -eq '') { $text = 'PS>' }
        "$text$escape]133;B$end"
    }.GetNewClosure()
}

# None where PSReadLine isn't: with a screen reader, or when they removed it.
# Commands are not told then, prompts are.
if ($null -ne $function:PSConsoleHostReadLine) {
    $global:__overterm.Read = $function:PSConsoleHostReadLine
    function global:PSConsoleHostReadLine {
        $line = & $global:__overterm.Read
        # Set again since, by a theme or an environment of Python's.
        if ("$function:prompt" -notlike '*__overterm*') { __overterm_wrap_prompt }
        if (-not [string]::IsNullOrWhiteSpace($line)) {
            $state = $global:__overterm
            $state.Running = $true
            $state.Error = __overterm_newest_error
            $command = ([string]$line).Trim()
            $url = __overterm_url $command.Substring(0, [Math]::Min($command.Length, 1900))
            # The terminal leaves out a mark of more than 2,048 bytes.
            $url = $url.Substring(0, [Math]::Min($url.Length, 1900)) -replace '%.?$', ''
            $said = "$([char]27)]133;C;cmdline_url=$url$([char]7)"
            if ("$($state.Features)" -like '*cursor*') { $said += "$([char]27)[0 q" }
            [Console]::Write($said)
            __overterm_title $command
        }
        $line
    }
}

__overterm_wrap_prompt
