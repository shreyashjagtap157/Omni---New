@echo off
:: Omni driver shell completion for CMD
:: Usage:
::   1. Save this file as omni-driver-completion.bat
::   2. Add to CMD auto-run:
::      reg add "HKCU\Software\Microsoft\Command Processor" /v AutoRun /d "C:\path\to\omni-driver-completion.bat" /f

setlocal

:: Define omni-driver commands and options.
:: This list must match the options the driver actually accepts. The
:: `completion_parity` integration test in compiler/omni-driver derives this
:: list from the driver's own --help output and fails if the two disagree,
:: so a new driver option cannot be added without updating this file.
set OMNI_COMMANDS=--help -h --run --native --source-bytes -o --output -O --opt-level

:loop
if "%1"=="" goto :end
if "%1"=="--help" goto :help
if "%1"=="-h" goto :help
if "%1"=="--native" goto :native
if "%1"=="--source-bytes" goto :source-bytes
if "%1"=="-o" goto :output
if "%1"=="--output" goto :output
if "%1"=="-O" goto :opt-level
if "%1"=="--opt-level" goto :opt-level
if "%1"=="--run" goto :run

:shift
shift
goto :loop

:help
echo Omni Compiler Driver - Available options:
echo   --help, -h          Show this help message
echo   --run               Execute with the reference machine (default)
echo   --native            Emit a native object file
echo   --source-bytes ^<FILE^>  Use file bytes as input builtins' source instead of input file's own bytes
echo   -o, --output ^<FILE^>   Set output artifact path
echo   -O, --opt-level ^<NUM^> Set optimization level (0-3)
goto :end

:native
echo Native object emission mode selected
goto :end

:source-bytes
shift
if "%1"=="" goto :end
echo Source bytes file: %1
goto :end

:output
shift
if "%1"=="" goto :end
echo Output file: %1
goto :end

:opt-level
shift
if "%1"=="" goto :end
echo Optimization level: %1
goto :end

:run
echo Reference machine execution mode selected
goto :end

:end
endlocal
