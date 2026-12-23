<p align="center">
  <img src="docs/assets/images/logo.svg" alt="fastify++ logo" width="88" height="88">
</p>

<h1 align="center">fastify++</h1>

<p align="center"><strong>Fast Spotify, frosted glass and liquid lyrics.</strong><br>A native Rust Spotify client, forked from <a href="https://github.com/crmne/spotifast">Spotifast</a>, with a liquid glass look, karaoke lyrics, and a lighter, cleaner interface.</p>

<p align="center">
  <a href="https://github.com/diquu/fastifypp"><strong>Repository</strong></a> |
  <a href="https://github.com/crmne/spotifast">Upstream Spotifast</a> |
  <a href="https://github.com/Astromations/Hazy">Hazy</a> |
  <a href="https://github.com/NMWplays/Liquid-Lyrics">Liquid Lyrics</a>
</p>

> [!NOTE]
> **fastify++** is an independent, community fork focused on visual and interaction polish.
> It keeps Spotifast's native playback core and Spotify Connect support, removes the MilkDrop
> visualizer and the player-bar background visualizer, and adds a liquid glass interface over
> blurred album art plus a Liquid Lyrics-inspired karaoke experience. It is not affiliated with
> Spotify or with the upstream Spotifast maintainer.

## What's new in fastify++

- **Liquid glass look.** The playing cover becomes a vivid, full-window frosted backdrop with
  drifting colour light and a soft veil. Panels for the sidebar, top bar, queue, friends, lyrics,
  and player bar float over it as rounded smoked-glass cards with two-layer shadows, a lit body
  gradient, frosted micro-grain, a top depth band, a specular pool that follows the pointer, an
  inner shoulder highlight, an accent caustic along the lower glass, and a hairline rim. The
  sidebar washes its corners with accent light, and the player bar's caustic breathes with the
  playing song's low end. Quick tiles, search pill, shelf covers, and the full-screen cover sit
  in frosted glass frames, with matching white fritted glass in the light palette. Sidebar,
  queue, friends and lyrics transitions settle with damped springs, and snap at once when the
  system asks for reduced motion.
- **Liquid Lyrics-inspired karaoke.** The sung line sits in a glowing glass card. In the lyrics
  panel and full screen, each word fills in the direction it reads (right to left included)
  at 60 fps with a flowing white-to-violet gradient, halo and glow, a gentle lift and pop on
  the word being sung, and a glint riding the fill frontier. Timing follows syllables and the
  pauses between words so long words linger and gaps hold the fill; the next line warms up
  just before its timestamp, scrolls into place ahead of time, and a flowing liquid underline
  carries a bead of light that ends with the line's own words rather than a long pause.
- **Full-window lyrics.** Lyrics open across the whole window, not only beside the player: the
  playing art fills it as a vivid blurred backdrop, slowly breathing behind drifting colour
  lights. Rows wrap and grow with the sung line, fade out smoothly at the viewport edges, and
  scroll with an eased follow. The cover and its title sit together on a floating smoked-glass
  card, and the header fades away after a few quiet seconds, then returns as soon as you move
  or press a key.
- **Spicetify palettes, ad blocking and richer sound.** Settings imports Spicetify
  `color.ini` themes as fastify++ custom themes, so desktop colour schemes carry over
  without a separate plugin. It can also install the bundled adblockify extension into a
  local Spicetify setup to block Spotify desktop ads and enable its Premium client state;
  that patches the separate Spotify app, not fastify++'s own playback.
  The equalizer now offers 83 named sound modes across seven groups, including the classic
  presets, tone and boost, genres, voice shaping, home and cinema, devices and moods, and
  live instruments, plus room for your own saved presets.
- **Speaks your system language.** The whole interface, backend state, sign-in pages and
  errors, credential messages, Spicetify import results and sound-mode names follow the
  system language live and update without a restart.
- **No Premium paywall.** fastify++ itself never asks for or displays a Spotify Premium
  plan, keeps credentials in the operating system's protected store, sends no telemetry and
  has no hosted service. Browsing, search, library management and Spotify Connect remain
  available whenever local playback is not offered for the account.
- **Linux and macOS support.** The same codebase builds for Windows, Linux and macOS, with
  native credential stores, desktop integration and update paths on each platform.
- **Updates that catch up at launch.** Automatic update checks retry with exponential backoff
  and an automatic download starts as soon as a new release is detected, whichever order the
  startup events arrive in.
- **EeveeSpotify-inspired polish.** Glassier header and player bar, softer pill controls,
  clearer visual hierarchy, and a proper About/Credits panel that credits Diquu and the projects
  this fork builds on. EeveeSpotifyReincarnated is used strictly as a visual and UX reference;
  no GPL code was copied.
- **Less clutter.** The mini player and its Winamp/Windows Media Player skin subsystem were
  removed completely, along with MilkDrop, the background player-bar visualizer, their
  settings, assets, tests and dependencies. The equalizer stays in Settings.
- **Rebranded for the fork.** Binary and command are `fastifypp`, data folders use `fastify++`,
  and desktop integration IDs use the fork's name. Existing Spotifast installs are separate
  applications and are not modified. The app, window, tray, shortcuts and About use the new
  black disc with three white wave arcs.
- **Fuller sound.** Soloist defaults to its highest audio quality setting (up to Lossless where
  the account supports it; otherwise the best available 320 kbps stream) with **Normalize
  volume** off, so tracks keep their mastered loudness instead of the quieter 160 kbps default.
- **Instant save confirmation.** Liking a song confirms it the moment the heart changes, with
  a small toast such as "Added to Liked Songs" (and "Removed from Liked Songs" when unliking)
  instead of waiting for Spotify's answer. Albums, artists, shows, episodes and multi-song
  selections confirm the same way with their library wording.
- **Clearer notifications and playlist picking.** Toast cards slide in from the bottom-right
  with a timer bar that pauses while hovered, and a repeated confirmation refreshes the same
  card instead of stacking another. A playlist edit shows the playlist's cover and a **View**
  button that opens it. Removing songs confirms the same way and adds an **Undo** button that
  puts them back where they were. **Move to playlist** sends songs to another playlist you can
  edit through the same picker, without the current one, and asks first when the destination
  already holds one of them. The add-to-playlist picker filters as you type, shows each playlist's
  cover, name and song count, counts multi-select checks beside **Done**, and creates a new
  playlist with the songs already attached. Recent confirmations and errors are kept on the
  **Notifications** page, opened from the bell button in the top bar or the command palette,
  newest first, with their local date and time and a **Clear notifications** button.
- **Discord Rich Presence, off by default.** Turn it on under **Settings → Discord Rich
  Presence** when you want it. While it is on and Discord is running, your profile can show the
  song, artists, album art, elapsed time, and a link back to the track, with a pause badge when
  playback is paused. It talks to Discord over its local IPC socket only. Spotify covers are
  sent through `image-cdn-fa.spotifycdn.com` because Discord's external-asset proxy can leave
  `i.scdn.co` covers blank. If a second "Listening to Spotify" card appears, it comes from
  Spotify's own Discord integration rather than fastify++: turn off **Display Spotify as your
  status** under Discord's **Settings > Connections > Spotify**, and turn off Spotify's Discord
  activity under Spotify's **Settings > Social**. Set `FASTIFYPP_DISCORD_RPC=0` to keep it off,
  or `FASTIFYPP_DISCORD_CLIENT_ID` to use your own Discord application.

## Your music, on your desktop

| Feature | What you can do |
|---|---|
| **Library and search** | Browse playlists, Liked Songs, albums, artists, and podcasts. Discover upcoming albums on artist pages and open their countdown to pre-save. Search the catalogue with filters for songs, artists, albums, playlists, podcasts and episodes; each filtered view loads more as you scroll, recent searches are one click away, and a pasted Spotify link opens directly. Search also checks Apple Music, Deezer, YouTube Music and SoundCloud for songs missing from Spotify (deduplicated against Spotify and each other) and opens them in their own service, with a browser search link for Amazon Music. Edit playlists you own: sort by title, artist, album, or duration, remove duplicates, duplicate or merge playlists, and add songs to several playlists at once. Copy a song's link, title, or artists from its menu. Save the playlist filter and order you use most as named Library views, pin them under the sidebar's **Views** control, and apply them from the sidebar or the command palette. |
| **Listen Later** | Save songs, albums and playlists to a local inbox with `a` on selected songs, an item's menu, the player bar's bookmark, or the command palette. The **Listen Later** page sorts them into **Inbox**, **Up next** and **Done**, with play now, triage and discard controls, and an Undo button on each change's message. Search the list, filter it by local tags, edit those tags, and move items up or down to set your own order. Everything is kept on this computer in `prefs.json`. |
| **Local files** | Play the local files your playlists list from a folder you choose in Settings, at any sample rate. Names show spaces and accents correctly, including in cached playlists. |
| **Lyrics** | Lyrics from Spotify when the playback session is signed in, with LRCLIB as fallback. Timed lyrics follow the song with word-by-word liquid karaoke fill, glow, and click-to-seek, and open into a full-screen view over blurred art. Shift lyric timing for the whole app or for one song, reload lyrics that arrived late, and choose among alternate LRCLIB versions. Change text size and line spacing, or hide instrumental gaps in Settings, and share the current line as a lyric card image. Temporary LRCLIB overloads retry and search; older cached lyrics remain available during outages. |
| **Spotify Connect** | Play on this computer or control playback on your other devices, including Google Cast speakers and groups. Cast devices appear as they are discovered; frequently and recently chosen outputs rise to the top. Remote volume keeps your chosen level while Spotify updates. |
| **Queue** | Add songs to the queue, or choose **Play next** to put a song or selection first when playing on this computer. |
| **Sleep timer** | Choose 5, 10, 15, 30, 45, 60, 90, or 120 minutes from the player bar, or type a custom length from 1 to 1,440 minutes. Volume fades out during the last few seconds and playback pauses when the timer ends. |
| **History and statistics** | A History page lists every play recorded on this computer, newest first, in pages of 50. Statistics shows listening time, top artists, albums, and songs for the last 7 days, 30 days, 90 days, 12 months, or all time, plus a This week comparison with the 7 days before and that week's top artist and song, insights for active days, busiest weekday, top artist and plays per active day, a 365-day activity heatmap, and current and longest streaks. Clearing history opens a warning and needs a second click on **Confirm clear history** before removing every play. |
| **Command palette** | Press `Ctrl+K` (`Cmd+K` on macOS) to run a command by name: go to Home, Listen Later, History, Statistics, Notifications, or Settings; play, pause, skip, shuffle, or repeat; open the queue, lyrics, or full-window lyrics; browse playlists, albums, artists, podcasts and episodes; apply a saved Library view; or jump to the playing artist or album, like the playing song, or save it to Listen Later. Recent commands and recent searches lead the list when it opens. |
| **Themes** | Choose light, dark, system appearance, or custom colours, with one theme for light mode and one for dark mode that switch with the system. Settings can also import Spicetify `color.ini` palettes as fastify++ custom themes. |
| **Desktop controls** | Use keyboard shortcuts and media keys, with `j`/`k` song-list movement and `g` chords for pages. Scale the main window from 20% to 500% with `Ctrl+Plus` and `Ctrl+Minus`, reset it with `Ctrl+0` (`Cmd` on macOS), or use **Settings > Appearance > Interface zoom**. System-wide shortcuts (by default `Ctrl+Alt`, `Ctrl+Option` on macOS) play, pause, skip, seek, change volume, like, shuffle and repeat while fastify++ is in the background; change their keys or turn them off in Settings. Selecting songs shows an action bar for play, queue, like, playlist, copy and clear. Keep music playing from the tray when supported by your desktop and settings, and start fastify++ with your computer, with its window or in the tray. |
| **Settings and credits** | Adjust playback, appearance, storage, proxy, and update preferences. About shows version information, links, and full project credits. |

## Install and build

fastify++ is currently built from source. You need a recent stable Rust toolchain
(the project uses the 2024 edition).

```sh
git clone https://github.com/diquu/fastifypp
cd fastifypp
cargo build --release
```

On Linux, install the ALSA and PipeWire development packages, `libxkbcommon`,
Wayland headers and `clang` before building. On macOS, install the Xcode command
line tools. On Windows, maintainers can run `powershell -File packaging\windows\build-release.ps1`
to build the release binary with the builder's home folder remapped.

The binary is `target/release/fastifypp` (`fastifypp.exe` on Windows). You can also install
it into Cargo's bin folder:

```sh
cargo install --git https://github.com/diquu/fastifypp --locked
```

Windows users can instead run the NSIS installer attached to the
[v0.1.5 release](https://github.com/diquu/fastifypp/releases/tag/v0.1.5). It installs for the
current user under `%LOCALAPPDATA%\Programs\fastify++` without administrator rights, closes a
running fastify++ copy if needed, adds Start Menu and Desktop shortcuts with the new icon,
refreshes the Windows icon cache, and registers an uninstaller in Windows Settings.
The installer is built from `packaging/windows/fastifypp.nsi` with NSIS 3.11.
Releases from v0.1.1 publish a signed `checksums.txt`, so the built-in updater can verify and
install later releases automatically, including silently on Windows. While a newer release is
available, an update button stays at the top right; one click downloads the signed installer, runs
it, and closes the running app. Copies installed from the v0.1 release need the new installer once,
then update themselves.

To try the interface with demo data and no Spotify account:

```sh
cargo run --features demo -- --demo
```

Upstream's prebuilt packages and the `spotifast.rocks` installer belong to Spotifast, not to
this fork. If you previously used Spotifast, you can keep it installed alongside fastify++;
fastify++ stores its own settings and caches in `fastify++` folders. On first launch it moves
the settings, sign-in, history and other files from the earlier `paolino\fastifypp` folders
into `fastify++`, so an existing sign-in keeps working without any `paolino` path.

If the built-in player stays on **Loading…** and the app reports that Spotify refused the
audio key, Spotify is blocking librespot playback for the account. Use **Set up Soloist**
from that banner or **Settings → Spotify Soloist** to play through Spotify's own Soloist
player, which fetches its audio separately. Soloist uses its highest audio quality setting
with volume normalization off by default; both remain adjustable under
**Settings → Spotify Soloist**.

## Start listening

1. Register fastify++ with Spotify, as the sign-in screen shows: in the
   [Spotify developer dashboard](https://developer.spotify.com/dashboard),
   click **Create app**, Spotify's name for this registration, with the
   redirect URI `http://127.0.0.1:8989/login` and **Web API** ticked. It takes
   about two minutes and gives you a Client ID.
   [Getting started](https://spotifast.rocks/getting-started/#make-a-spotify-app)
   has the steps.
2. Paste the Client ID into fastify++ and choose **Sign in with Spotify**.
   Approve access in your browser, then return to the app to see your library.
3. To listen on this computer, open the device menu in the bottom player bar
   and choose **Set up playback here**, also available in Settings.
4. Complete the separate playback approval in your browser. Your computer
   appears as a Spotify Connect device named **fastify++**.

fastify++ has no Premium prompt of its own. When Spotify allows local playback
for the account, the setup above enables it; otherwise browsing, searching,
library management and controlling other Spotify Connect devices keep working.

Library access and local playback have separate approvals. fastify++ remembers
both using your computer's protected storage. See
[Getting started](https://spotifast.rocks/getting-started/) for the full walkthrough
and [How it connects](https://spotifast.rocks/how-it-connects/) for the details.

## Lyrics

Open the lyrics panel beside the player, or go full screen for a focused view with the cover
and track heading. Lines with timing follow playback at 60 fps, can be clicked to seek, and
fade into view near the edges. The next line warms up and scrolls into place just before it
starts, and word fill follows the words' syllables and gaps instead of crawling through long
instrumental breaks. Scrolling by hand pauses following; **Follow** picks the song back up.
Lyrics come from Spotify when available, then from LRCLIB.

The lyrics tools adjust timing for the current song without changing the shared offset, reset
that song's timing, reload lyrics that arrived wrong or late, and pick another version when
LRCLIB offers several. Per-song offsets are saved in Settings and survive restarts.

## Guides and help

The upstream guides at **[spotifast.rocks](https://spotifast.rocks/)** still describe the
shared features and workflows:

| You want to… | Read |
|---|---|
| Sign in, set up playback, or configure themes, fonts, and proxies | [Getting started](https://spotifast.rocks/getting-started/) |
| Learn shortcuts, command-line controls, and updates | [Everyday use](https://spotifast.rocks/using-spotifast/) |
| Check storage sizes, clear cached audio and find stored files | [Settings and files](https://spotifast.rocks/settings-and-files/) |
| Understand scrolling performance and reduce loading delays | [Make it even faster](https://spotifast.rocks/make-it-even-faster/) |
| Fix "Spotify refused the audio key" or "Spotify is being slow" | [When something goes wrong](https://spotifast.rocks/troubleshooting/) |
| Understand what is stored and sent | [Privacy](https://spotifast.rocks/privacy/) · [How it connects](https://spotifast.rocks/how-it-connects/) |
| Check Spotify and librespot limitations | [What Spotify allows](https://spotifast.rocks/what-spotify-allows/) |
| Report a fork issue | Open an issue on [diquu/fastifypp](https://github.com/diquu/fastifypp/issues) |

## Contributing

To look at the interface without a Spotify account, run:

```sh
cargo run --features demo -- --demo
```

Translations live in `assets/i18n/` and use gettext PO catalogs. Run `cargo test` before
sending changes. See [CONTRIBUTING.md](CONTRIBUTING.md) for the upstream contribution
guidelines that still apply to the shared core.

## Credits and acknowledgements

**fastify++** is built by [Diquu](https://github.com/diquu) and stands on the shoulders of these projects:

- **fastify++** by Diquu ([diquu/fastifypp](https://github.com/diquu/fastifypp)): the fork's liquid
  glass interface, liquid karaoke lyrics, full-screen presentation, and About panel.
- **Spotifast** by Carmine Paolino ([crmne/spotifast](https://github.com/crmne/spotifast)):
  the upstream application, native Rust/egui core, librespot playback, Spotify Connect,
  localization, and documentation. MIT licensed.
- **Hazy** by Astromations ([Astromations/Hazy](https://github.com/Astromations/Hazy)):
  visual direction inspiration: translucent surfaces, soft bloom, and violet accents.
  fastify++ contains no Hazy code.
- **Liquid Lyrics** by NMWplays ([NMWplays/Liquid-Lyrics](https://github.com/NMWplays/Liquid-Lyrics)):
  interaction inspiration for the liquid karaoke fill, glow, progress, and full-screen
  presentation. fastify++ is an independent Rust/egui implementation, not a port.
- **EeveeSpotifyReincarnated** by SideloadLabs
  ([SideloadLabs/EeveeSpotifyReincarnated](https://github.com/SideloadLabs/EeveeSpotifyReincarnated)):
  visual and UX reference for a polished, friendly music-app feel. EeveeSpotifyReincarnated is
  an independent iOS project under GPL-3.0; fastify++ only drew inspiration from its design and
  does not include or derive code from it.

fastify++ also uses [librespot](https://github.com/librespot-org/librespot),
[egui](https://www.egui.rs), [fastframe](https://fastframe.dev), the
[Inter](https://rsms.me/inter/) typeface (OFL), and [Lucide](https://lucide.dev) icons (ISC).

**fastify++** is an independent project and is not affiliated with Spotify, Spotifast's
maintainer, or the projects listed above. Spotify is a trademark of Spotify AB.

Licensed under the [MIT License](LICENSE). The original copyright notice is retained; see
[LICENSE](LICENSE) for details.
