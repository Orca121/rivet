# Input method evidence

Status: NOT MEASURED on this machine. Reproducible steps are below.

The app renders CJK text in the diff sample. Rendering text is not the same
as an input method. The steps below test the IME.

## Windows

1. Install the Microsoft Pinyin IME and a dead-key layout such as
   US-International.
2. Start the release app.
3. Focus the 10 MB editor.
4. Type Chinese with Pinyin. Confirm the preedit string and the committed
   characters.
5. Type a dead key sequence such as an apostrophe then `e`. Confirm `é`.
6. Repeat in the merge custom-resolution path.

## macOS

1. Enable the Pinyin - Simplified input source and ABC - Extended.
2. Start the release app.
3. Repeat the CJK and dead-key steps.

## Linux

1. Enable IBus with a Pinyin engine and a dead-key keyboard variant.
2. Start the release app.
3. Repeat the CJK and dead-key steps.

## Platforms

Windows: steps only, not run. macOS and Linux: untested.
