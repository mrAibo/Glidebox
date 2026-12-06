<div align="center">

<img src="Docs/assets/logo.svg" alt="Glidebox logo" width="92">

# Glidebox

**Keep your files in your own Telegram account, with a simple desktop app to manage them.**

Free. No ads. Your files go straight between your computer and Telegram, with no extra server in the middle.

[Download](https://github.com/mrAibo/Telegram-Drive/releases) · [Changelog](CHANGELOG.md) · [Privacy](PRIVACY.md)

</div>

![Glidebox showing a folder of files](screenshots/dashboard-warm.webp)

Glidebox (formerly Telegram Drive) turns the storage in your Telegram account (Saved Messages and your own channels) into a tidy file manager. You sign in with your own Telegram account, and the app talks to Telegram directly. There is no separate account to create and no third-party server that stores your files.

> Glidebox is an independent project and is not affiliated with Telegram. Your files stay subject to Telegram's own limits, so keep another copy of anything important.

## What you can do

- **Folders.** Use Saved Messages or Telegram channels as folders, in grid or list view, with search, sorting and multi-select.
- **Upload and download.** Add files or whole folders, or drag and drop. A transfer queue keeps going in the background and lets you pause, retry or cancel.
- **Previews and playback.** Look at images, read PDFs, play audio and stream video without downloading first.
- **Backups of a computer folder.** The Backups wizard walks you through copying a folder to Telegram in three steps. It starts as upload-only and never deletes anything unless you turn that on.
- **Sharing links.** Create password-protected download links for files (they work while the app is running on your computer).
- **WebDAV.** Optionally open your files in a file manager on your computer. It is off by default and only reachable from your own machine.
- **Optional encryption.** Encrypt files on your computer before they are uploaded. This is a beta feature without an independent security audit, so test it first and keep your passphrase and recovery bundle safe. A lost one cannot be recovered.
- **Six styles.** Warm, Light, Dark, Graphite, Midnight and Pastel, or follow your system.
- **24 languages.**

| Backups wizard | Pick a style |
| --- | --- |
| ![Backups wizard](screenshots/backups-wizard.webp) | ![Choosing a style in settings](screenshots/settings-styles.webp) |

| Dark | Midnight | Pastel |
| --- | --- | --- |
| ![Dark style](screenshots/dashboard-dark.webp) | ![Midnight style](screenshots/dashboard-midnight.webp) | ![Pastel style](screenshots/dashboard-pastel.webp) |

## Download and install

Get the installer for your system from the [Releases page](https://github.com/mrAibo/Telegram-Drive/releases). Desktop builds are published for Windows, macOS (Intel and Apple Silicon) and Linux (AppImage, Debian, RPM and Arch packages). Windows and macOS also have builds that run without installing (see the table). Android and Google TV builds are a signed APK published as a separate Android release on the same page when one is ready; desktop releases contain no APK ([Download Android](https://github.com/mrAibo/Telegram-Drive/releases)). Only download Telegram Drive from this repository's Releases. Files of release 4.4.0 still carry the old name `Telegram.Drive_…`; later releases are named `Glidebox_…`.

| Platform | Download |
| --- | --- |
| **Windows x64** | [Installer](https://github.com/mrAibo/Telegram-Drive/releases/download/v4.4.0/Telegram.Drive_4.4.0_x64-setup.exe) · [Portable zip](https://github.com/mrAibo/Telegram-Drive/releases/download/v4.4.0/Telegram.Drive_4.4.0_x64-portable.zip) |
| **macOS — Apple Silicon** | [DMG](https://github.com/mrAibo/Telegram-Drive/releases/download/v4.4.0/Telegram.Drive_4.4.0_aarch64.dmg) · [App archive, no install](https://github.com/mrAibo/Telegram-Drive/releases/download/v4.4.0/Telegram.Drive_aarch64.app.tar.gz) |
| **macOS — Intel** | [DMG](https://github.com/mrAibo/Telegram-Drive/releases/download/v4.4.0/Telegram.Drive_4.4.0_x64.dmg) · [App archive, no install](https://github.com/mrAibo/Telegram-Drive/releases/download/v4.4.0/Telegram.Drive_x64.app.tar.gz) |
| **Linux x64** | [AppImage](https://github.com/mrAibo/Telegram-Drive/releases/download/v4.4.0/Telegram.Drive_4.4.0_amd64.AppImage) · [Debian](https://github.com/mrAibo/Telegram-Drive/releases/download/v4.4.0/Telegram.Drive_4.4.0_amd64.deb) · [RPM](https://github.com/mrAibo/Telegram-Drive/releases/download/v4.4.0/Telegram.Drive-4.4.0-1.x86_64.rpm) · [Arch](https://github.com/mrAibo/Telegram-Drive/releases/download/v4.4.0/telegram-drive-bin-4.4.0-1-x86_64.pkg.tar.zst) |
| **Android phones and tablets** | [Signed APK](https://github.com/mrAibo/Telegram-Drive/releases) in the separate Android release (Android 7.0 or newer) |
| **Android TV / Google TV** | [Signed APK](https://github.com/mrAibo/Telegram-Drive/releases) (same package) |

**Running without installing.**
- **Windows:** unzip the portable zip and start the `.exe` inside. It needs the WebView2 runtime, which Windows 10 and 11 already include. The app still stores its settings and session in your user profile, and you update it by downloading the new zip.
- **macOS:** unpack the `.app.tar.gz` archive and start the `.app` inside.

**Start at login.** On Windows, macOS and Linux, turn on **Settings → General → Start at login**. With background mode on, the app then starts in the tray.

## First steps

Telegram requires every app to use its own API ID and API hash. Glidebox does not ship shared ones, so you create yours once; it is free:

1. Open [my.telegram.org](https://my.telegram.org) and sign in with your phone number.
2. Choose **API development tools** and create an application with any name.
3. Copy the **API ID** and **API hash**.
4. Start Glidebox and paste them into the sign-in screen. They stay on your device.
5. Sign in to Telegram. On desktop you can scan the QR code with your phone, or use your phone number and the code Telegram sends. Enter your Telegram two-step verification password if asked.
6. Open **Saved Messages**, or create a folder, and drag in some files.

![The sign-in screen](screenshots/sign-in.webp)

Treat the API hash, login codes, passphrases and WebDAV links like passwords. Never post them in issues or screenshots.

## Privacy and security

- Your settings, session and caches are stored on your own device. The API hash is kept in the operating system's credential store.
- Standard uploads are ordinary Telegram uploads. Encrypted uploads send only ciphertext.
- Crash reporting is off unless you opt in. The local REST API and WebDAV server are off by default and listen only on `127.0.0.1`.
- There are no ads and no license servers.

Details are in the [Privacy Policy](PRIVACY.md). To report a vulnerability, see the [Security Policy](SECURITY.md).

## Guides

- [Folder Sync guide](SYNC_GUIDE.md): how backups and sync behave, and how conflicts are handled.
- [WebDAV guide](WEBDAV_GUIDE.md): open your files in a file manager.
- [REST API reference](REST_API_Documentation.md): the optional local API for scripts.
- [Testing guide](TESTING.md): what the test suites cover.

## Build from source

You need Node.js (CI uses 22), the stable [Rust](https://rustup.rs/) toolchain and the [Tauri 2 prerequisites](https://v2.tauri.app/start/prerequisites/) for your system.

```bash
git clone https://github.com/mrAibo/Telegram-Drive.git
cd Telegram-Drive/app
npm ci
npm run tauri dev      # run the app
npm run tauri build    # create installers
```

Behavioral tests are end-to-end only. From `app/`, run `npm test` and `npm run build:verify`; see [TESTING.md](TESTING.md) for the rest.

## Help

Report problems that contain no private data through [GitHub Issues](https://github.com/mrAibo/Telegram-Drive/issues).

## License

Changes made in this repository are MIT-licensed. The original code it is based on was published without a license and belongs to its author; see LICENSE.
