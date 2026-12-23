---
title: Privacy
description: What Spotifast stores on your computer, what it sends and to whom, and what it never collects.
nav_order: 4
---

Spotifast is a desktop app that runs entirely on your computer. It has no
account of its own, no server, no telemetry, no analytics, and no advertising.
Its author receives nothing about you or how you use it.

This page covers the Spotifast app, version 0.8.0 and later. Earlier versions
kept sign-ins in files instead of the system credential store; update to a
current release.

## What stays on your computer

- **Spotify sign-ins.** The grants Spotify issues when you sign in, and the
  reusable playback credential, are kept in the system credential store:
  Credential Manager on Windows, Keychain on macOS, and Secret Service on
  Linux. The Flatpak, which cannot read your other passwords, seals them in
  its own folder with a key the Secret portal keeps for it. On Windows a copy encrypted for your Windows account also stays in
  the data folder, for when Credential Manager loses it. Your Spotify
  password never passes through Spotifast; you sign in on Spotify's own
  pages. A proxy password, if you set one, uses the same store.
- **Settings and history.** Settings, window positions, recent plays, the
  last session and themes live in the config directory. A copy started from
  the Windows ZIP keeps them, its state and its caches in `spotifast-data`
  next to it, so anyone who can read that folder, on a shared USB drive say,
  can read them. Importing Spicetify palettes reads local `color.ini` files
  and writes theme JSON files into the themes folder. Installing the
  Spicetify ad blocker writes the extension and `config-xpui.ini` in the
  Spicetify folder and runs the local `spicetify` command. Nothing is
  uploaded.
- **Caches.** Downloaded audio, artwork, lyrics and library metadata live in
  the cache directory and can be deleted at any time.
- **Log.** `spotifast.log` records errors and diagnostics. It stays on your
  computer and never contains credentials; share it only if you choose to
  attach it to a bug report. Setting `FASTIFYPP_DIAGNOSTICS=1` before starting
  the app adds periodic memory and cache counters to the same local log. It
  turns on no upload and adds no setting.

[Settings & Files](/settings-and-files/) lists every location and what is safe
to delete. **Sign out** in Settings removes the stored credentials and the
cached library metadata: playlists, Home and Liked Songs.

## What is sent, and to whom

Spotifast connects only to the services below.

- **Spotify.** Sign-in, your library, search, playlists, playback and Spotify
  Connect all go to Spotify, under your account. Spotify's own
  [privacy policy](https://www.spotify.com/legal/privacy-policy/) applies to
  that data. Home's **Made for you** and **Your top mixes** requests send an
  already verified Web API access token to Spotify's Home service as well as
  the playback session's Login5 bearer and client token. The resulting cards
  are cached in memory for ten minutes and saved in the account-scoped Home
  cache for the next start. Both caches are cleared on sign-out. If the Made
  for you request fails, the Web API receives playlist-name searches
  for approximate suggestions. Home's **New releases** request sends the
  playback session's Login5 bearer and client token to Spotify's Pathfinder
  service, which answers with the account's feed of new releases; when it
  cannot, the Web API is asked for the followed artists and their latest
  albums. The shelf is saved in the same Home cache.
- **Other music services, when searching.** Every search also sends the
  query text, with no account or device identifier, to the public catalogues
  of Apple Music (the iTunes Search API), Deezer, YouTube Music and
  SoundCloud (the site's public web API). Results are used only to show
  songs missing from Spotify and disappear when the search changes. Amazon
  Music cannot be searched without an account, so fastify++ opens its search
  page in your browser only when you choose the Amazon Music button.
- **LRCLIB.** When the lyrics panel is open and neither Spotify nor, for a
  local file, the file itself has lyrics for the song, Spotifast sends its
  artist, title, album and length to [lrclib.net](https://lrclib.net).
  Nothing identifying you is included. Short overloads are retried within a
  20-second lookup budget, respecting `Retry-After`; search can recover when
  the exact lookup is temporarily unavailable. A failed lookup can use older
  cached lyrics, but never caches an outage as a missing transcription.
- **GitHub.** Once a day, Spotifast asks GitHub for the latest release. You
  can turn automatic checks off in Settings. At startup checks retry with
  exponential backoff, and an available release downloads automatically when
  automatic updates are on; downloading fetches files from GitHub. No Spotify
  data is sent.
- **Your local network.** Spotifast looks for Spotify Connect speakers over
  mDNS and talks to the ones you choose.
- **Discord, only when you turn it on.** Discord Rich Presence is off by
  default and is enabled in Settings. While it is on, signed in, and Discord is
  running, fastify++ sends the playing song's title, artists, album, cover URL,
  length and position, a localized activity name ("music with fastify++" or its
  translation), a pause badge when playback is paused, and buttons linking to
  the track on Spotify and to the fastify++ releases page on GitHub to the
  Discord desktop app on this computer, over Discord's local IPC socket.
  Discord then decides what to show on your profile and to your friends, and
  fetches the cover from Spotify's image servers; nothing goes to a fastify++
  server. The card updates when the interface language changes. Turn it off in
  Settings, or set `FASTIFYPP_DISCORD_RPC=0` before starting the app. Set
  `FASTIFYPP_DISCORD_CLIENT_ID` to use your own Discord application.

Links you open from the app open in your browser. fastify++ has no
analytics, ad network, or server of its own.

## This website

spotifast.rocks counts page visits with [Plausible](https://plausible.io/data-policy),
which uses no cookies and collects no personal data. The app itself contains
no analytics.

## Questions

Ask on [GitHub](https://github.com/crmne/spotifast/issues).

## Optional Spotify Soloist

Enabling [Soloist](/soloist/) downloads Spotify's separate software from
`soloist-builds.spotifycdn.com`. It makes its own Spotify connections under
Spotify's privacy policy, including any diagnostics its binary implements.
Spotifast's proxy does not configure those streaming connections. The personal
key is saved in the system credential store, but Soloist requires it in the
running process's arguments. Spotifast does not log those arguments or the
child's output. Pairing state is stored in Spotifast's private state folder
and removed at sign-out. Its unauthenticated local control socket is bound
to loopback only, never to the LAN. See the setup page for details and limits.
