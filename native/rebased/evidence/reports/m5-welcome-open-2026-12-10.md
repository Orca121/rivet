# M5 welcome page: open a path

Date: 2026-12-10 (Asia/Shanghai).
Host: Windows 11, x64.

## Scope

The welcome page can open a repository by path. It does not show a native
file dialog and does not expand `~`.

## Behavior

| Key | Action |
|---|---|
| `o` | Open the path field |
| Enter | Open the typed path as a repository |
| Esc | Close the path field |

A relative path resolves from the process working directory. A path that is
not a repository shows the Git error on the Status surface.

## Evidence

```
cargo test -p rebased-core --lib
test result: ok. 174 passed; 0 failed

cargo test -p rebased-app
test result: ok. 4 passed; 0 failed
```

The check started the app from a scratch directory with a settings file that
had no recent repository, then typed a relative path.

| Screenshot | Action |
|---|---|
| `evidence/screenshots/m5-welcome-input.png` | Key `o`: the path field appears |
| `evidence/screenshots/m5-welcome-opened.png` | Type `repo`, then Enter: Status shows the three entries of that repository |

## Limits

- No file dialog. The user types the path.
- No `~` expansion and no environment variable expansion.
- The field does not autocomplete a recent path.
