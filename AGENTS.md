# Windows release builds

After changing the Agentix app on Windows, run these commands from the repository root before handing off the work.

```powershell
cargo build --locked --release --target-dir target -p agentix
.\windows\setup-tinyasr.ps1
```

Verify that `target\release\agentix.exe` is up to date. The Windows taskbar shortcut uses this fixed path. If you use a separate target directory for testing, still complete the standard release build. If the running app locks the executable, report the blocked update and preserve the existing shortcut.
