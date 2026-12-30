# Security Policy

## Supported Versions

Only the latest stable release of **Vigía** receives security fixes.

| Version | Supported |
| ------- | --------- |
| `0.6.x` (latest) | Yes |
| `< 0.6.0` | No |

## Reporting a Vulnerability

Please **do not** open a public GitHub issue for security vulnerabilities.

Instead, report vulnerabilities privately through [GitHub Security Advisories](https://github.com/PabloRS98/vigia/security/advisories/new) or via [pablors.net](https://pablors.net).

## Security Guarantees

- Vigía **never** writes to `HKCU` from the elevated helper (`--admin-task` is strictly reserved for `HKLM`, services, scheduled tasks, restore points, and system cleanup).
- Child processes execute hidden (`CREATE_NO_WINDOW`).
- Auto-updates are strictly restricted to `https://github.com/PabloRS98/vigia/releases/download/` and verified fail-closed against `SHA256SUMS.txt`.
- Local backups and optional Windows restore points protect system changes.

## Integrity Verification

```powershell
Get-FileHash .\Vigia_*_windows_x64.exe -Algorithm SHA256
```

Compare the output with the matching line in `SHA256SUMS.txt` attached to the release.
