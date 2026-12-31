<div align="center">
  <h1><img src="res/readme/logo.png?raw=true"/></h1>

  [![Actions Status](https://github.com/agersant/polaris/workflows/Build/badge.svg)](https://github.com/agersant/polaris/actions)
  [![codecov](https://codecov.io/github/agersant/polaris/graph/badge.svg?token=EQqCmBEf2T)](https://codecov.io/github/agersant/polaris)
  [![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE-MIT)

  ![Polaris Web UI](res/readme/web_ui.png?raw=true "Polaris Web UI")
</div>

# About this fork

**This is a fork of [agersant/polaris](https://github.com/agersant/polaris) by [Antoine Gersant](https://github.com/agersant)**, who created Polaris. Most of what makes this work is the original project. If you are looking for the official version, or want to support Polaris, please go there. This fork is not affiliated with it, so please don't report problems with this version to the original project.

It is made for the matching web client, [tsboom/polaris-web](https://github.com/tsboom/polaris-web), and adds:

- **Playlists:** public playlists that other users can open, descriptions and creation dates.
- **AIFF playback:** AIFF files are sent as WAV, which browsers can play without losing quality.
- **Lengths:** WAV and AIFF files, and MP3 files with unexpected data, show how long they are.
- **LPs and mixes:** lists of long albums and of files over 30 minutes, kept in memory so they load fast.
- **Genres:** the genres of every album for filters, and a guess for mixes that have none.
- **Song tags:** comments, BPM and labels of many songs in one request.
- **Collections:** each client can leave out the music of some folders.
- **Accounts:** users can choose a display name and change their own password.
- **Who is online:** who is listening, and to what.
- **History:** each user can see what they listened to. Nobody else can, including admins.
- **Browser cache:** browsers keep thumbnails, and always check for a newer start page.

There are no ready-made downloads of this fork. To use it, build it and the web client yourself:

1. Install [Rust and the other dependencies](docs/SETUP.md#from-source-on-linux), and build the web client as described in [its README](https://github.com/tsboom/polaris-web#using-it).
2. Build and start the server, with the path of the web client's `dist` directory:
   ```sh
   git clone https://github.com/tsboom/polaris.git
   cd polaris
   cargo run --release -- -f -w ../polaris-web/dist
   ```
3. Open http://localhost:5050.

Back up your data before you switch from another version of Polaris. Playlists may be upgraded, and older versions can't read them afterwards.

The rest of this page comes from the original project. Its downloads, packages and badges are for the official version.

# About Polaris

Polaris is a self-hosted music streaming server, to enjoy your music collection from any computer or mobile device. It is free and open-source software, without any kind of premium version.

The goals of this project are:
- 🔥 Exceptional performance and responsiveness
- 📚️ First-class support for large music collections (100,000+ songs)
- 📦️ Ease of installation, deployment and maintenance
- ✨ Beautiful user interface

# Features

- 🖥️ Runs on Windows, Linux, BSD, or through Docker
- 🔊 Support for `flac`, `mp3`, `mp4`, `mpc`, `ogg`, `opus`, `ape`, `wav` and `aiff` files
- 🌈 Dark mode variants and customizable color palette
- 💿️ Browse your music by album, artist or genre
- 📂 Browse your music as a file tree
- 🌊 Song audio-waveform visualization
- 🏷️ Support for multi-value fields in song metadata (eg. multiple artists per song)
- 🔍️ Powerful search functionality with per-field queries
- ⚙️ Plain-text configuration also editable with built-in UI
- 👥 Setup multiple users, each with their own playlists
- 📱 Listen to your music on the go:
  - Polaris Android ([Google Play Store](https://play.google.com/store/apps/details?id=agersant.polaris) · [F-Droid](https://f-droid.org/packages/agersant.polaris/) · [Repository](https://github.com/agersant/polaris-android))
  - Polarity ([Demo](https://www.hackster.io/hardcoder/polarity-a-music-player-for-polaris-8cd4eb) · [Repository](https://github.com/p-dial8891/Polarity)) [third-party]

# Installation

[Installation documentation](docs/SETUP.md)

[Streaming from remote devices](docs/DDNS.md)

[![Packaging status](https://repology.org/badge/vertical-allrepos/polaris-streaming.svg?columns=3)](https://repology.org/project/polaris-streaming/versions)

# Documentation

- 📒 [Changelog](CHANGELOG.md)
- 🔧 [Configuration](docs/CONFIGURATION.md)
- 👷 [Contribute to Polaris](CONTRIBUTING.md)
- 🛟 [Maintenance Runbooks](docs/MAINTENANCE.md)

The Polaris server API is documented via OpenAPI, every installation of Polaris features this interactive documentation. To access it, open http://localhost:5050/api-docs/ in your browser on the machine running Polaris.
