@echo off
set /p VERSION=Version: 
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0Release.ps1" -Version "%VERSION%"
pause
