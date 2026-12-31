<p align="center">
  <img src="crates/app/assets/icon-1024.png" width="128" alt="Requiem icon">
</p>

<h1 align="center">Requiem</h1>

<p align="center">
  A clip recorder and editor for macOS, Windows and Linux.<br>
  It keeps the last few minutes of your game ready. Press a key when something happens, trim it, share the file.<br>
  Free and open source. No account, no online service, no ads, no watermark.
</p>

Requiem is based on [HasteClip](https://github.com/HasteClip/hasteclip) by Kaillr, under the [GNU GPL, version 3 or later](LICENSE). It is a separate project: it isn't official, and it isn't endorsed by HasteClip or its author.

## Contents

- [Status](#status)
- [Getting started](#getting-started)
- [Features](#features)
- [Platform support](#platform-support)
- [Building from source](#building-from-source)
- [Releasing](#releasing)
- [License](#license)

## Status

Download the [latest release](https://github.com/TaxPhobiaDevs/requiem/releases/latest):

| System | File | First launch |
|---|---|---|
| Windows | `Requiem-win-Setup.exe` (or the portable zip) | Not code signed: SmartScreen warns. *More info*, then *Run anyway*. |
| macOS 13+ (Apple Silicon) | `Requiem-mac-arm64.dmg` | Drag it to Applications. Not notarised: allow it in *System Settings → Privacy & Security*. |
| Linux (x86_64, glibc 2.39+) | `Requiem-linux-x64.AppImage` | Make it executable and run it. ffmpeg is included. |

On Linux there is also `Requiem-linux-x64.tar.gz`, to unpack and run with `./requiem`. Use it on KDE Plasma older than 6.8: there, Plasma gives its direct screen and window capture only to an app at a fixed path, which an AppImage isn't, so the AppImage records through the desktop portal and follows X11 windows only.

The app checks only [this repository's releases](https://github.com/TaxPhobiaDevs/requiem/releases) for updates, installs them when you quit, and can be told not to in *Settings → App*.

Requiem keeps its own settings, cache and library, apart from those of the project it is based on, and does not read them.

## Getting started

1. **Open Requiem.** Clipping starts right away. It keeps the last minute in memory, and nothing is written to your drive until you save. A copy installed from a release also starts with your computer, in the tray or menu bar (on Linux, if your desktop has a tray). *Settings → App* turns that off.
2. **Play.** When something happens, press <kbd>Alt</kbd> + <kbd>F10</kbd> (<kbd>Option</kbd> + <kbd>F10</kbd> on macOS).
3. **Find it in your library.** The clip lands under *Today*, in its game's folder. Click it to watch, then **Edit** to trim it or **Share** to send it.

**Sources** is what goes into your clips: the screen or a game's window, your microphone, desktop sound, single apps and webcams. **Settings** has the clip length, resolution, frame rate, quality, file format, clips folder and more shortcuts.

Clips are saved in a `requiem` folder in your Videos folder (Movies on macOS), one folder per game. You can change this in *Settings → Clips*.

On macOS, the first launch asks for **Screen & System Audio Recording** and **Input Monitoring**. On Linux, the desktop asks which screen to share the first time you record or open **Sources**, and on Wayland it may ask to allow global shortcuts. On Windows nothing is asked, except microphone access if it is off for desktop apps.

## Features

### Clip and record

- **Replay buffer** of the last 5 seconds to 1 hour, saved with a shortcut.
- **Game detection.** Running games are recognised, and the last game played stays the active one while a browser or the desktop is in front, until it closes.
- **Clips named after the play**, for Counter-Strike 2, Dota 2, League of Legends and osu!. Other games' clips are named by the time.
- **Recording** straight to disk. A crash or power loss still leaves a playable file.
- **Whole sessions:** record a game or app from the moment it opens until it closes.
- **Go live** on Twitch, YouTube, Kick or a server of your own, several at once, beside clipping and recording.
- **Hardware encoding** of H.264, or AV1 where the machine can.
- **Sound as sources.** Microphone, desktop sound or single apps, each in the clip's sound, on its own track, or both.
- **Only the sound you want.** Record everything the computer plays, or only the game you're playing, with Discord if you like, plus any app you add.
- **Webcams**, images, text, videos and web pages on top of the picture.
- **Screenshots.**

### Edit, watch and share

- **Frame-accurate trimming** and cutting out parts. Only the frames around each cut are re-encoded.
- **A lane per audio track**, with volume drawn along the timeline.
- **Crop**, and **export smaller copies** at a lower resolution or frame rate, or to fit a size.
- **Non-destructive:** the original recording is kept until you free up its space.
- **A library** grouped by day and game, with collections, search and rename.
- **Share the file:** copy it, drag it out, or use your system's share sheet.
- **Export and import** clips with their edits, markers and collections as one `.requiem` file. Clips from other recorders can be imported too.
- **[Control from other apps](docs/control.md)** on the same computer, such as a Stream Deck.

## Platform support

| Feature | macOS | Windows | Linux |
|---|:-:|:-:|:-:|
| Replay buffer, recording, editor, library | ✅ | ✅ | ✅ |
| Copy, export and import | ✅ | ✅ | ✅ |
| Named clips, per-app sound, webcam | ✅ | ✅ | ✅ |
| Several webcams, other displays, windows, images, text and videos in the video | ✅ | ✅ | ✅ |
| A web page in the video (alerts, chat) | ✅ | ✅ | ✅ (see below) |
| Record a single game or app window | ✅ | ✅ | ✅ (see below) |
| Drag clips out, system share sheet | ✅ | ✅ | Drag out on Wayland (no share sheet) |
| Frame blending | ✅ | ✅ | ✅ |
| Go live (streaming) | ✅ | ✅ | ✅ |
| Automatic updates | ✅ | ✅ | ✅ |
| Screenshots | ✅ | ✅ | ✅ |
| Game capture for fullscreen games | Not needed | ✅ | Not needed |

**Games and apps on Linux:** every window on KDE Plasma, on X11 desktops, and on Sway and other desktops with the ext window capture protocols (Sway 1.11 and later). On GNOME, the windows of X11 apps, which includes games run through Proton or Wine; GNOME doesn't let apps follow its native Wayland windows, so record the whole screen for those.

**Web pages on Linux** are drawn by Chromium's engine ([CEF](https://bitbucket.org/chromiumembedded/cef), the one OBS uses), on your graphics card where it can. It isn't part of the download: the first time you add a web page, Requiem downloads it once from its releases (about 107 MB). It keeps it in `~/.local/share/requiem`. A build of your own can use an engine you unpack yourself, with `REQUIEM_WEB_ENGINE_DIR=<folder>`.

**Encoders:** VideoToolbox on macOS. NVENC, AMF or Quick Sync through Media Foundation on Windows. NVENC or VA-API through ffmpeg on Linux, with x264 when there's no GPU encoder. A stream gets an encoder of its own (on Linux, always ffmpeg's).

**Frame blending** captures several times faster than the clip's frame rate and blends those pictures into each frame, for smooth motion.

**Game capture** handles fullscreen games that Windows' own capture records as a frozen picture, or without their cursor (such as fullscreen OpenGL games like osu!). It uses [OBS Studio](https://obsproject.com)'s game capture hook, loaded into the game the way OBS loads it, which anti-cheat software lets in. It's on by default, for the Screen source and for each Window source, and turned off in that source's settings on the Sources page: then the clip shows what Windows shows, overlays drawn by other apps included. It's never used on Counter-Strike 2, Roblox or Destiny 2, which don't allow it, nor on a game it can't get into: one that runs as administrator while Requiem doesn't, or whose anti-cheat keeps it out (it's tried twice per launch of the game). The source's settings say which game it's recording, or why it can't. The anti-cheat named there is found from its files, [AreWeAntiCheatYet](https://areweanticheatyet.com)'s list and a few known games.

**Named clips** read what the game reports itself. Counter-Strike 2 and Dota 2 use Valve's Game State Integration; Dota 2 also needs `-gamestateintegration` in its launch options. League of Legends uses its Live Client Data API. osu! needs [tosu](https://github.com/tosuapp/tosu) or gosumemory running.

## Building from source

You need:

- [Rust](https://rustup.rs) (stable).
- [ffmpeg](https://ffmpeg.org) on your `PATH`, or next to the app. The editor, thumbnails and playback use it, and so does encoding on Linux. On macOS, run `brew install ffmpeg`; on Windows, `winget install Gyan.FFmpeg`. On Linux, your distribution's ffmpeg must encode and decode H.264. Debian, Ubuntu and Arch's packages do. Fedora's own `ffmpeg-free` doesn't, so use RPM Fusion's: `sudo dnf swap ffmpeg-free ffmpeg --allowerasing`.
- On Linux: a C compiler, clang, and the PipeWire, D-Bus, ALSA and FFmpeg (libavcodec) headers. On Fedora, run `sudo dnf install gcc clang-devel pipewire-devel dbus-devel alsa-lib-devel ffmpeg-free-devel`. On Debian or Ubuntu, run `sudo apt install build-essential libclang-dev libpipewire-0.3-dev libdbus-1-dev libasound2-dev libavcodec-dev libswresample-dev`. You also need an xdg-desktop-portal for your desktop (GNOME, KDE Plasma, wlroots, Hyprland). Without the FFmpeg headers it still builds, but playback decodes through ffmpeg processes: no instant play or full-quality scrubbing.

Then build and run:

```sh
git clone https://github.com/TaxPhobiaDevs/requiem.git
cd requiem
cargo run --release
```

On macOS, a build run from a terminal asks for permissions on the terminal app's behalf: macOS asks about the terminal, not Requiem. To give it permissions of its own, run `scripts/run-mac.sh` instead: it runs the build as "Requiem Dev", an app signed with a certificate that stays the same (your Apple Development one, which Xcode makes for free), so you allow Screen Recording once and it stays allowed through every rebuild. On Windows, `pwsh scripts/fetch-game-hook.ps1` puts OBS Studio's game capture hook in `target/game-hook`, where a development build finds it. These are signed GPLv2 files that run as separate programs. Without them, games are recorded with Windows' own capture only.

### Project structure

| Crate | Purpose |
|---|---|
| `crates/app` | The desktop app (egui): library, player, editor, sources, settings |
| `crates/capture` | Screen and audio capture, mixing, encoding and writing files |
| `crates/media` | Probing, preview decoding and rendering edits |

## Releasing

Releases are cut by hand: run *Actions → Release → Run workflow* on `main`, or on the `beta` branch for a pre-release, which installed apps don't update to. [semantic-release](https://semantic-release.gitbook.io) picks the version from the [Conventional Commits](https://www.conventionalcommits.org) since the last `v*` tag: `fix:` makes a patch release, `feat:` a minor one, `feat!:` or a `BREAKING CHANGE:` footer a major one.

| System | Built by | Release files |
|---|---|---|
| Windows | `scripts/release.ps1`, with [Velopack](https://velopack.io), ffmpeg and OBS Studio's game capture hook | `Requiem-win-Setup.exe`, a portable zip and the update packages |
| macOS | `scripts/release-mac.sh` | `Requiem-mac-arm64.dmg`, and `Requiem-mac-arm64.zip` with its `.sha256` for updates |
| Linux | `scripts/release-linux.sh` | `Requiem-linux-x64.AppImage` and `Requiem-linux-x64.tar.gz`, each with its `.sha256`, and the web page engine |

Before the first release, the repository needs:

- GitHub Actions turned on, with permission to write releases (the workflow uses its own `GITHUB_TOKEN`).
- For macOS, a self-signed code signing certificate named `Requiem`, as a base64 `.p12` in the `MAC_SIGNING_P12` secret, with its password in `MAC_SIGNING_PASSWORD`. Without them the app is signed ad hoc: it loses its permissions with every version and can't update itself.

The Windows installer isn't code signed, and the macOS app isn't signed or notarised by Apple, so both systems warn on first launch.

## License

Requiem is free software under the [GNU General Public License, version 3 or later](LICENSE). It is based on HasteClip, © Kaillr; copies and changed versions must stay under the same license, with their source available and the copyright notices kept.

The name "Requiem" and its icon aren't covered by that license; see [TRADEMARKS.md](TRADEMARKS.md).

The release packages bundle [ffmpeg](https://ffmpeg.org) (GPL), the [Hanken Grotesk](https://fonts.google.com/specimen/Hanken+Grotesk) font (SIL Open Font License) and, on Windows, [OBS Studio](https://obsproject.com)'s game capture hook (GPL-2.0-or-later).
