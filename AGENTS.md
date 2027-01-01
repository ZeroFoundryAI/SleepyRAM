# Release privacy

Block publication if any check fails, is skipped, or leaves an unresolved finding. This applies equally to local, CI and manual uploads, including older releases.

1. Review all reachable commit authors, messages, paths, changes, tags, PRs and public notes. Use a project identity and a no-reply address. Keep operator and workstation identifiers out of this repository.
2. Build from the intended clean revision using Build Desktop.cmd. Remap compiler paths even when stripping symbols. Exclude private configurations, backups, tooling logs and debug artifacts.
3. Supply additional workstation names, personal identifiers and internal project or directory names locally via RELEASE_PRIVATE_TERMS separated by semicolons. Never commit those values. Run python scripts/release_privacy.py on every exact upload including binaries, examples, ZIPs, checksums and release text. Inspect image metadata and rendered output separately. Review dependencies and static security findings. The scanner is a backstop and cannot recognize every secret.
4. Test the scanned executable, compare its SHA-256 with the manifest, and recheck all files after any change. Publish only the tested bytes. Verify the public digest for each asset, the tag commit and the latest link. If a leak is found, review prior releases and rotate any exposed credentials.
