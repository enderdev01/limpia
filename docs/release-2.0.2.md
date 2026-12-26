## Limpia 2.0.2

- **Faster reopening**. Limpia reuses a saved disk scan less than 10 minutes old. If files have changed since then, you can rescan manually. Scans made without Full Disk Access expire immediately.
- **Smoother scrolling**. Long lists only draw the rows you can see.
- **Less background work**. Limpia redraws the window and samples system activity less often when idle. It also queries Docker and the iOS Simulator tools just once per launch.

### Install

1. Download `Limpia-2.0.2.dmg` and drag **Limpia** to Applications.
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

SHA-256 of `Limpia-2.0.2.dmg`: see `Limpia-2.0.2.dmg.sha256` attached to this release.
