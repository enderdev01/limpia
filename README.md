<p align="center">
  <img src="docs/images/banner.png" alt="Limpia: a native macOS disk cleaner that only deletes what your tools can rebuild" width="100%">
</p>

<p align="center">
  <a href="https://github.com/enderdev01/limpia/releases/latest"><img src="https://img.shields.io/github/v/release/enderdev01/limpia?style=flat-square&color=111111&label=release" alt="Release"></a>
  <img src="https://img.shields.io/badge/macOS-12%2B-111111?style=flat-square" alt="macOS 12+">
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-111111?style=flat-square" alt="MIT license"></a>
</p>

<p align="center">
  <b>English</b> · <a href="README.es.md">Español</a>
</p>

<p align="center">
  <a href="https://github.com/enderdev01/limpia/releases/latest"><b>Download</b></a> ·
  <a href="https://enderdev01.github.io/limpia/">Website</a> ·
  <a href="#what-it-does">What it does</a> ·
  <a href="#install">Install</a> ·
  <a href="#how-it-decides-what-is-safe">Safety</a> ·
  <a href="#privacy">Privacy</a> ·
  <a href="#build-from-source">Build from source</a>
</p>

Limpia measures your whole disk, shows where the space goes, and frees it without touching your work. It deletes permanently only what a tool can rebuild: build folders of projects you have not touched in a while, package manager caches, app caches and logs. Anything else you choose goes to the Trash, and your system, your keys and your personal data cannot be selected at all.

It is a native app written in Rust that follows your light or dark appearance and accent color. It runs on your Mac only: it has no networking code, so it sends nothing anywhere.

> The interface is in Spanish. The screen names below are the ones you see in the app, with a translation in parentheses.

## What it does

### Inicio (Home)

One card per disk (free space and a usage bar), one card each for **Desarrollo** and **Basura** with what is ready to clean, and a map of the whole disk where every block is a folder sized by what it takes. The last scan of the startup disk is kept, so the app opens instantly while a fresh scan runs. With full disk access, a scan less than 10 minutes old is used as is, unless you cleaned something since; **Volver a analizar** always measures again.

<p align="center">
  <img src="docs/images/inicio.png" alt="The Inicio screen: disk cards, cleaning totals and a treemap of the disk" width="100%">
</p>

### Explorar (Explore)

Browse any folder like in the Finder, with back, forward and breadcrumbs. Each folder shows a list sorted by size and a treemap. Hatched blocks are folders that can be rebuilt. Right-click a row or block to open it, show it in the Finder, copy its path, clean what can be rebuilt (the folder itself, or every build folder inside a project), or move it to the Trash. Protected folders say why the Trash option is disabled.

<p align="center">
  <img src="docs/images/explorar.png" alt="The Explorar screen: a folder list next to a treemap, with hatched blocks for folders that can be rebuilt" width="100%">
</p>

### Desarrollo (Development)

What your developer tools rebuild on their own. Each row says how it comes back.

- **Build folders in idle projects**, grouped by tool: `node_modules`, `.next` and similar, `target` (Cargo, Maven), Unity `Library`, .NET `bin` and `obj`, Gradle and Flutter `build`, CocoaPods `Pods`, Python `.venv`, PHP `vendor`, Godot and Unreal caches. Only projects untouched for 2 months are pre-selected; you can switch to 1 month.
- **Tool caches**: npm, npx, pnpm, Yarn, Bun, Gradle, Cargo, uv, pip, Go, Homebrew, CocoaPods, Electron, node-gyp and Xcode DerivedData. Xcode device support and Playwright browsers are listed but not pre-selected.
- **iOS simulators** over 100 MB, erased with `xcrun simctl erase` (the simulator stays, without the apps you installed in it). Not pre-selected, and only when it is shut down.
- **Docker**: images no container uses and the build cache. Volumes are never touched. Not pre-selected.

A project counts as active if any of its own files changed or its Git repository got a commit or a branch switch. Build output and `.git` do not count. In a repository with several projects, touching any part keeps all of them active.

<p align="center">
  <img src="docs/images/desarrollo.png" alt="The Desarrollo screen: build folders grouped by tool, with how long each project has been idle" width="100%">
</p>

### Basura (Junk)

- **App caches**, grouped by app: `~/Library/Caches`, the caches inside sandboxed app containers, and the caches Chromium and Electron apps keep inside Application Support. Apple's own caches are skipped. An app that is open is locked until you quit it.
- **Logs** in `~/Library/Logs`.
- **Cookies** of Chrome, Brave, Edge, Firefox and Safari. Never pre-selected: deleting them signs you out of every site and frees almost nothing.
- **Downloaded installers**: `.dmg`, `.pkg` and `.iso` files in your home folder and in Downloads. They go to the Trash. Not pre-selected.
- **Emptying the Trash**. Not pre-selected.

<p align="center">
  <img src="docs/images/basura.png" alt="The Basura screen: app caches grouped by app, logs and installers" width="100%">
</p>

### Recursos (Resources)

CPU and memory per app, right now and in total since the app opened, with helper processes counted under their app. The top cards show memory and swap, CPU load and how many apps are open. Filter by open or background apps and sort by total CPU, memory or current CPU. Right-click an app to quit it (it asks like its own Quit command would, so it can ask you to save) or show it in the Finder. Only processes of your user account are listed.

## Install

**Requirements:** macOS 12 or later on an Apple Silicon Mac. On an Intel Mac, [build from source](#build-from-source).

1. **[Download the DMG](https://github.com/enderdev01/limpia/releases/latest)** (`Limpia-X.Y.Z.dmg`) and drag *Limpia* to Applications. To check the download, compare `shasum -a 256 Limpia-X.Y.Z.dmg` with the `.sha256` file next to it in the release.
2. Open it. The app is ad-hoc signed and **not notarized**, so macOS blocks the first launch:
   - macOS 15 and later: try to open it, then go to **System Settings → Privacy & Security**, scroll to *Security*, click **Open Anyway** and confirm.
   - macOS 12 to 14: right-click *Limpia* in Applications, choose **Open** and confirm. **Open Anyway** works too.
3. On first launch Limpia asks for **Full Disk Access**. **Abrir Ajustes del Sistema** opens the right pane; turn Limpia on and reopen it. Without it, macOS asks folder by folder (Desktop, Documents, Downloads, external disks) and some folders, such as the Trash, cannot be measured. **Analizar sin permiso** scans with what macOS allows.

## How it decides what is safe

Every rule lives in [`src/rules.rs`](src/rules.rs), and [`src/clean.rs`](src/clean.rs) is the only file that deletes anything.

**Permanent deletion needs proof.** A build folder is only offered when the file that shows which tool made it sits next to it. A `target` folder without a `Cargo.toml` or `pom.xml` beside it is left alone.

| Folder | Needs next to it | Comes back with |
|---|---|---|
| `node_modules` | `package.json` | `npm install` |
| `.next`, `.nuxt`, `.svelte-kit`, `.turbo`, `.parcel-cache`, `.angular`, `.astro` | `package.json` | the next web build |
| `target` | `Cargo.toml` or `pom.xml` | `cargo build` or `mvn package` |
| `Library` (Unity) | `ProjectSettings/ProjectVersion.txt` | opening the project in Unity |
| `bin`, `obj` (.NET) | `obj/project.assets.json` | `dotnet build` |
| `build`, `.gradle` | `build.gradle` or `build.gradle.kts` | `gradle build` |
| `.dart_tool`, `build` (Flutter) | `pubspec.yaml` | `flutter pub get` |
| `Pods` | `Podfile.lock` | `pod install` |
| `.venv`, `venv` | `requirements.txt`, `pyproject.toml` or `Pipfile` | `pip install` |
| `vendor` (PHP) | `composer.lock` | `composer install` |
| `.godot` | `project.godot` | opening the project in Godot |
| `Intermediate`, `DerivedDataCache` (Unreal) | a `*.uproject` file | opening the project in Unreal |

Projects are searched only in the visible folders of your home folder, never inside `Library`, hidden folders or `.app` bundles. Folders under `wp-content` are skipped, because WordPress plugins and themes ship with their dependencies inside.

**Checked twice.** The same rules that propose an item run again right before it is deleted. If the folder changed since the scan, or a symlink now points somewhere else, Limpia refuses and asks you to scan again.

**Symlinks are never followed.** A path that goes through a symlink is never deleted permanently. When a deleted folder contains a symlink, only the link is removed, never what it points to.

**Nothing in use.** If a running program works inside a project, or its command line mentions the folder, the item shows a warning and is not pre-selected. Right before cleaning, Limpia checks the working folders of all running processes again and skips any project that became busy. A `node_modules` without a lockfile is not pre-selected either, because reinstalling could bring other versions. Caches of apps that are open are locked until you quit them.

**Everything else goes to the Trash.** Installers and anything you pick in Explorar are moved to the Trash, so you can put them back. Some things cannot even be moved there:

- your home folder and any folder that contains it, and anything reached through a symlink
- everything outside your home folder, except apps in `/Applications` and files on external disks
- the standard folders themselves (Desktop, Documents, Downloads, Library, Movies, Music, Pictures, Public, Applications) and the folders directly inside `~/Library`
- `~/.ssh`, `~/.gnupg`, `~/.aws` and `~/.kube`
- data macOS cannot recover inside `~/Library`: Keychains, iCloud Drive, CloudStorage, Mail, Messages, Accounts, Calendars, Preferences, Safari, Group Containers and Passes

**You confirm every action.** Before anything happens, a dialog says how much will be freed, what is deleted for good, what goes to the Trash, and what else changes (signed out of sites, simulators reset, Trash emptied).

**Scanning changes nothing.** Reading the disk never downloads files that are only in iCloud, and files with several hard links and APFS clones are counted once.

## Privacy

- Limpia has no networking code and no dependency that makes network requests. No analytics, no update checks, no account. You can verify it in [`Cargo.toml`](Cargo.toml) and the source.
- It writes one file: the last scan of the startup disk (folder names, sizes and dates) in `~/Library/Caches/dev.onilabs.limpia/disco.bin`, so the next launch opens instantly. It is safe to delete, and Limpia never lists it as junk.
- The only programs it runs are `ps` (to see which folders running programs use), `defaults read -g AppleAccentColor` (to use your accent color), `xcrun simctl` (to list and erase simulators), `docker system df` and `docker builder/image prune` (only if Docker is installed), and `open` (to show the Full Disk Access pane in System Settings).

## Build from source

Requires macOS 12 or later, [Rust](https://rustup.rs) stable (1.95 or later, which eframe 0.38 requires) and the Xcode Command Line Tools (`xcode-select --install`).

```sh
git clone https://github.com/enderdev01/limpia.git
cd limpia
./build.sh                      # build/release/Limpia.app, ad-hoc signed
open build/release/Limpia.app
```

`./build.sh debug` builds `build/debug/Limpia.app`. On an Intel Mac this produces an Intel build. `cargo test` runs the unit and UI tests. To try the app on a fake home folder instead of yours, run a debug build with `LIMPIA_HOME=/path/to/fake-home cargo run`; in that mode Limpia does not touch simulators, Docker or the Trash.

## Contributing

Bug reports and pull requests are welcome. Read [CONTRIBUTING.md](CONTRIBUTING.md) first: open an issue before a pull request, and keep anything that deletes files inside `src/clean.rs`, checked by `src/rules.rs`. Report security problems privately, as described in [SECURITY.md](SECURITY.md).

## License

MIT, see [LICENSE](LICENSE).

Names of tools and apps (npm, Xcode, Docker, Chrome and others) are used only to say what Limpia cleans. Limpia is not affiliated with any of them.
