# yeda-android

<!-- embed -->
The Android app is for reading and annotating your library on a phone or tablet. Adding references, citation graphs, literature tables, finding PDFs and citing stay in the terminal app. The interface is high-contrast and has no animations, so it suits e-ink screens.

<p>
  <img src="screenshots/list.png" height="370" alt="Reference list">
  <img src="screenshots/detail.png" height="370" alt="A paper">
  <img src="screenshots/annotations.png" height="370" alt="Annotations">
  <img src="screenshots/reader.png" height="370" alt="Reader">
</p>

Install the APK from the [latest release](https://github.com/yuvve/yeda/releases/latest). Pre-releases are betas. It needs Android 8 or later.

## Getting started

Create a library on a computer with `yeda init`. On the phone, grant file access, then pick the library synced by Syncthing or clone it with git. The setup wizard lists the library's PDF storage so you can connect it before opening a paper.

## Features

- **Browse:** filter by collection, tag or saved search; search with the terminal app's syntax, or build the search in a filter form where picking several values ORs them; sort.
- **Paper page:** open or add PDFs, preview annotations, edit the Markdown note, change status, tags and collection.
- **Reader:** the same as on the desktop, with Zotero-compatible annotations, column mode and a pen mode (the pen draws, a finger pans, a palm is ignored). An e-ink mode (Settings → Display → E-ink screen) shows one page at a time, turned by swiping, with black ink.
- **Open with:** PDFs from outside the library open with their annotations in a `<file>.annotations/` folder.
- **Sync:** commits, merges `origin` and pushes over HTTPS. Conflicting annotation files are merged annotation by annotation; any other conflict stops the sync.
- **PDFs:** connect or add a phone folder, WebDAV or Dropbox under Settings → PDF storage. Passwords and tokens are kept in the Android Keystore. Dropbox signs in through the Dropbox app, or the browser without it.

The app icon is from Flaticon: [Knowledge graph icons created by Jagat Icon - Flaticon](https://www.flaticon.com/free-icons/knowledge-graph).
<!-- /embed -->

## Building

```sh
npm ci && npm run build:reader -w yeda-reader      # at the repository root
cd yeda-android
npx tauri android build --apk --target aarch64     # needs ANDROID_HOME and NDK_HOME
npm run build && cargo run -p yeda-android         # the same app on the desktop
```

`src-tauri/gen/android` is committed because it is customized. Pushing an `android-v*` tag builds a signed APK and publishes it as a pre-release; a `v*` release includes it too.
