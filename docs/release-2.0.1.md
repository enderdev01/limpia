## Limpia 2.0.1

Two fixes for 2.0.0.

- **Disk map**: APFS clones (copies that share the same space on disk) are now counted once, like hard links. Before, the map could show more space than the disk holds, for example hundreds of GB of temporary Chrome copies under *macOS*.
- **Dock icon**: the open app now keeps the Limpia icon instead of showing the default logo of its window library.

The space of a group of clones is shown in the first copy the scan finds, so it can move from one folder to another between scans.

### Install

1. Download `Limpia-2.0.1.dmg` and drag **Limpia** to Applications.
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

SHA-256 of `Limpia-2.0.1.dmg`: see `Limpia-2.0.1.dmg.sha256` attached to this release.
