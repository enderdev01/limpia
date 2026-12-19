## Limpia 2.0.0

First public release. Limpia is a native macOS disk cleaner: it measures the whole disk, shows where the space goes, and deletes permanently only what a tool can rebuild. Anything else goes to the Trash. The interface is in Spanish.

- **Inicio**: one card per disk, what is ready to clean, and a map of the whole disk. The last scan is kept, so the app opens instantly.
- **Explorar**: browse any folder with a list sorted by size and a treemap. Hatched blocks can be rebuilt. Right-click to clean what can be rebuilt or move something to the Trash.
- **Desarrollo**: build folders (`node_modules`, `target`, `.next`, Unity `Library`, `Pods`, `.venv` and more) in projects untouched for 2 months (or 1), tool caches (npm, pnpm, Yarn, Cargo, Gradle, pip, Homebrew, Xcode DerivedData and more), iOS simulators and Docker images.
- **Basura**: app caches grouped by app, logs, browser cookies, downloaded installers and the Trash.
- **Recursos**: CPU and memory per app, now and since it opened. Quit apps from here.

How it stays safe: a build folder is only offered when the file that proves which tool made it sits next to it (`package.json`, `Cargo.toml`, `pubspec.yaml`...); the rules run again right before every deletion; symlinks are never followed; projects and caches in use are not pre-selected, and caches of open apps are locked until you quit them; your keys, iCloud Drive, Mail, Keychains and system folders cannot be selected. Every action asks for confirmation first. Limpia has no networking code.

### Install

1. Download `Limpia-2.0.0.dmg` and drag **Limpia** to Applications.
2. This build is ad-hoc signed and **not notarized**. The first time:
   - macOS 15 and later: try to open it, then go to **System Settings → Privacy & Security**, scroll down to *Security*, click **Open Anyway** and confirm.
   - macOS 12 to 14: right-click **Limpia** in Applications, choose **Open** and confirm.
3. Give it **Full Disk Access** when it asks, then reopen it, so it can measure every folder.

### Known limitations

- Apple Silicon only. On an Intel Mac, build from source (`./build.sh`), see the README.
- Requires macOS 12 or later.
- Not notarized (see above).
- The interface is only in Spanish.

### Checksum

SHA-256 of `Limpia-2.0.0.dmg`: see `Limpia-2.0.0.dmg.sha256` attached to this release.
