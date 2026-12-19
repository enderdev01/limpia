# Security policy

## Reporting a vulnerability

Please **do not open a public issue** for a security problem. Use GitHub's private reporting instead:
[Report a vulnerability](https://github.com/enderdev01/limpia/security/advisories/new).

Include what you found, how to reproduce it (a folder layout that triggers it is ideal), and the Limpia and macOS versions.
You can expect a first answer within 7 days. Fixes ship in a new release and are credited in its notes unless you prefer otherwise.

## Supported versions

Only the latest release receives fixes.

## Threat model

Limpia is a local disk cleaner. It runs as your user, has no networking code and sends nothing off the machine. The risk is
deleting something that should stay.

- Permanent deletion is limited to what `src/rules.rs` recognizes (build folders with their proof file next to them, known tool
  caches, app caches, logs, browser cookie files), and the rules run again right before each deletion in `src/clean.rs`.
- Paths that go through a symlink are never deleted permanently, and deleting a folder never follows the links inside it.
- Moving to the Trash is refused for the home folder, system locations, `~/.ssh`, `~/.gnupg`, `~/.aws`, `~/.kube` and personal
  data in `~/Library` (`rules::protected`).
- With Full Disk Access, Limpia can read everything your user can. It only stores folder names, sizes and dates of the last scan
  in `~/Library/Caches/dev.onilabs.limpia/disco.bin`.
- Release builds are ad-hoc signed and not notarized unless the release notes say otherwise.

In scope: anything that makes Limpia delete, move or empty something outside these rules, including races between the check and
the deletion (time-of-check to time-of-use), symlink or hard link tricks, crafted folder names, and paths outside the home folder;
anything that makes it send data off the machine; a release asset that does not match its published checksum.

Out of scope: data loss from an action the confirmation dialog described correctly, and attacks that already need code running as
your user, unless they use Limpia to cross a privilege boundary.
