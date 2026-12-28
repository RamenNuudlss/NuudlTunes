<h1 align="center">
  <picture>
    <source media="(prefers-reduced-motion: reduce)" srcset="docs/images/opening.png">
    <img alt="NuudlTunes. Built for automation." src="docs/images/opening.webp" width="100%">
  </picture>
</h1>

**NuudlTunes is a reskinned [Flacora](https://github.com/spotbye/Flacora) built for automation.** Follow an artist, drop in a playlist or take a whole discography, then walk away. It leaves out what is already on your Plex server, goes to another server when one fails, and keeps trying for up to three days.

<p>
  <a href="https://github.com/RamenNuudlss/NuudlTunes/releases/latest/download/NuudlTunes-windows-x64.exe"><img alt="Download for Windows" src="docs/images/button-windows.svg" height="46"></a>&nbsp;
  <a href="https://github.com/RamenNuudlss/NuudlTunes/releases/latest/download/NuudlTunes-linux-x64.AppImage"><img alt="Download for Linux" src="docs/images/button-linux.svg" height="46"></a>
</p>

For Windows 10 and 11 (x64), and as an AppImage for Linux (x64). There is nothing to install: keep the file in a folder of your own and open it. The Windows build is not code-signed, so SmartScreen may ask before the first start; choose **More info**, then **Run anyway**. On a Mac or an ARM machine you can [build it yourself](docs/BUILDING.md).

## One night with nobody at the computer

<picture>
  <source media="(prefers-reduced-motion: reduce)" srcset="docs/images/one-night-still.svg">
  <img alt="A timeline drawn as a noodle. 11:10 PM: you close the window, and NuudlTunes moves to the tray and keeps going. 12:30 AM: a new album is out; you follow the artist, so its 12 songs join the queue. Five are already in Plex and are left out. 12:41 AM: a server stops answering, and the next songs come from another one in the same quality. 1:05 AM: now nothing answers, and the songs wait 2 minutes, then 5, then 15. 1:27 AM: it works again, and the queue goes on by itself. 7:30 AM: seven new songs, and nobody clicked anything." src="docs/images/one-night.svg" width="100%">
</picture>

The night is made up, but the app does every step of it by itself. This is what it looks like when a server goes down halfway through:

![The Downloads page. A banner says that Tidal isn't answering, that two songs wait and will go on without you, and that the next try is in 5 minutes. Another song is downloading from Qobuz meanwhile.](docs/images/server-down.png)

## Set it up once

1. **Add your extensions.** Downloads come from the same `.fext` packages that Flacora uses. They are separate projects and not included, and without them NuudlTunes downloads nothing.
2. **[Connect Plex](#connect-plex)**, so that nothing is downloaded twice.
3. **Pick a quality** at the top of **Downloads**.
4. **Pick a service** at **Service After Resolving** under **Settings > Queue**. Songs from Spotify or Apple Music links then no longer wait for you to choose one.
5. **Follow your artists** and turn on **Auto-Download All** on the **Artists** page.
6. **Turn on Keep Running in the Background** under **Settings > Queue**.

After that it only stops for what it can't decide: links that may be to different recordings, a song that Plex has in another version, or one that no service has.

**Coming from Flacora?** Close Flacora, then start NuudlTunes. The first start copies your settings, library, queue and extensions. Flacora's own folder stays as it is, so both keep working.

## Everything it adds to Flacora

### Keeps trying until it downloads

<img alt="" src="docs/images/cover-trying.svg" width="28%" align="left">

- When a server fails, a song goes on with another downloader, then with another service that has the same recording in your quality.
- If nothing works, songs wait and try again for up to three days, also after a restart.
- Servers that are down or ask for fewer requests are left alone for a while. A banner says which.
- It is one switch under **Settings > Queue**, on from the start.

<br clear="left">

### Skips what you already have

<img alt="" src="docs/images/cover-plex.svg" width="28%" align="left">

- Connect a Plex music library, and songs you own are marked **In Plex** and left out.
- An artist's page shows how much of every album you have: all of it, 5 of 12 tracks, or none.
- When Plex only has another version, such as a live recording, you are asked first.
- **Show Skipped** lists what an import left out and where you have it.

<br clear="left">

![An artist's page with album covers. A line under each shows how much of it is in Plex, such as 5 of 12.](docs/images/artist.png)

### Follows your artists

<img alt="" src="docs/images/cover-follow.svg" width="28%" align="left">

- Follow an artist, and the app looks for new singles and albums every six hours while it is open.
- With **Auto** on, new releases download by themselves. Without it, they wait for you on Downloads.
- The **Artists** page lists everyone you follow, with a switch for each of them and one for all.

<br clear="left">

![The Artists page with five followed artists. Automatic downloads are on for all of them, and two have a new release.](docs/images/following.png)

### Takes whole libraries at once

<img alt="" src="docs/images/cover-library.svg" width="28%" align="left">

- Right-click a track, album, playlist or artist and choose **Move to Downloads** to take all of it, without repeats.
- Import a CSV of up to 100,000 songs, 10,000 new ones at a time. Exports from Exportify, TuneMyMusic, Soundiiz, Shazam and Apple Music work, as does any sheet with Title and Artist columns.
- Songs are listed by name and cover first, and you can take out any of them.
- What an import can't find can be saved as a new CSV.

<br clear="left">

### Works in the background

<img alt="" src="docs/images/cover-background.svg" width="28%" align="left">

- Close the window, and NuudlTunes goes on from the tray by the clock. Its icon tells how many songs are done.
- Click the icon to open the window again, or right-click it to pause the queue or quit.
- Downloads, retries, imports and followed artists also go on while the window is minimized.
- New downloads never wait behind an old pause, and paused songs say so.

<br clear="left">

### One quality for everything

<img alt="" src="docs/images/cover-quality.svg" width="28%" align="left">

- Choose Best Available, Hi-Res Only or CD once, whichever extension ends up with the song.
- Click the quality of any song in the queue to change it, or change all that wait.
- Best Available takes CD where a service has nothing higher, instead of failing.

<br clear="left">

### Keeps itself up to date

<img alt="" src="docs/images/cover-update.svg" width="28%" align="left">

- A popup tells you when a new version is out and what changed.
- One button downloads it, checks it and restarts the app.

<br clear="left">

### Puts the covers first

<img alt="" src="docs/images/cover-look.svg" width="28%" align="left">

- A new look with big album art, tabs across the top and a noodle for a progress bar.
- The queue shows names and covers instead of links, and long queues stay fast.
- Seven styles, six of them in light and dark: Black Garlic, Shoyu, Spicy Miso, Tonkotsu, Nori, Narutomaki and Shio.
- An opening animation, which is the one at the top of this page. It plays at the first start, or at every start if you like it.

<br clear="left">

![One Library page cut into seven diagonal strips, each in another style](docs/images/styles.png)

Flacora's library, player, tag editor, lyrics and FLAC verifier are all still here. The [changelog](CHANGELOG.md) has the changes by version. The bands and covers in these pictures are made up.

## Connect Plex

1. Open **Library** and choose **Connect Plex**.
2. Enter your server's address, such as `192.168.1.5:32400`, and your [Plex token](https://support.plex.tv/articles/204059436-finding-an-authentication-token-x-plex-token/).
3. Pick your music library.

NuudlTunes only reads the track list and never changes anything on the server. The token is saved unencrypted in the app's data folder on your computer and is sent only to that server.

## Help

See [Troubleshooting](docs/TROUBLESHOOTING.md), or [open an issue](https://github.com/RamenNuudlss/NuudlTunes/issues). Please report problems with NuudlTunes here rather than to Flacora.

## Credits and license

NuudlTunes is a modified version of [Flacora](https://github.com/spotbye/Flacora) 1.1.0 by [spotbye](https://github.com/spotbye) and [afkarxyz](https://github.com/afkarxyz), who built the downloader, library, player and verifier underneath. If you like it, [support Flacora's developer](https://afkarxyz.gumroad.com/coffee). It has been changed by [RamenNuudlss](https://github.com/RamenNuudlss) since December 2026 and is not made or endorsed by Flacora's authors.

Like Flacora, it is free software under the [GNU General Public License v3](LICENSE). The interface is drawn with [CPUI](https://github.com/DEEIX-AI/cpui); the typefaces are M PLUS 2 and Dela Gothic One, and the icons are from Lucide. Their licenses are in [assets/licenses](assets/licenses).

## Disclaimer

Service names and logos identify compatible music services and belong to their owners. Use NuudlTunes only for content you have permission to download, and follow the laws and service terms that apply to you.
