# Accessibility and keyboard evidence

Status: NOT MEASURED on this machine. Reproducible steps are below.

## Windows

1. Start the release app.
2. Open Windows Narrator or inspect the UI Automation tree with
   Accessibility Insights.
3. Confirm that the toolbar buttons, the Log list, the editor, the diff rows
   and the merge resolve buttons expose names and roles.
4. Use Tab, Shift-Tab, Enter and the arrow keys only. Confirm that you can
   reach every surface, switch the Log layout and resolve a conflict.

## macOS

1. Enable VoiceOver.
2. Inspect the accessibility tree with Accessibility Inspector.
3. Repeat the keyboard-only navigation.

## Linux

1. Enable Orca and the AT-SPI tree with Accerciser.
2. Repeat the keyboard-only navigation.

## Platforms

Windows: steps only, not run. macOS and Linux: untested.
