<img alt="NuudlTunes logo, a pink-swirled fish cake" width="112" src="assets/appicon.png" align="left">

# NuudlTunes

A reskinned [Flacora](https://github.com/spotbye/Flacora) with quality-of-life improvements: it knows what is already on your Plex server, keeps an eye on the artists you follow, and puts the album art first.

<br clear="left">

![An artist's page with twelve album covers; a line under each shows how much of it is already in Plex](docs/images/artist.png)

## Download

| System | File |
| --- | --- |
| Windows 10 and 11 (x64) | [NuudlTunes-windows-x64.exe](https://github.com/RamenNuudlss/NuudlTunes/releases/latest/download/NuudlTunes-windows-x64.exe) |
| Linux (x64) | [NuudlTunes-linux-x64.AppImage](https://github.com/RamenNuudlss/NuudlTunes/releases/latest/download/NuudlTunes-linux-x64.AppImage) |

There is nothing to install: keep the file in a folder of your own and open it. The Windows build is not code-signed, so SmartScreen may ask before the first start; choose **More info**, then **Run anyway**. On a Mac or an ARM machine you can [build it yourself](docs/BUILDING.md).

**Coming from Flacora?** Close Flacora, then start NuudlTunes. The first start copies your settings, library, queue and extensions. Flacora's own folder stays as it is, so both keep working.

NuudlTunes downloads nothing by itself. It uses the same `.fext` extension packages as Flacora, which are separate projects and are not included here.

## What it adds to Flacora

**Your Plex server**
- Connect a Plex music library, and tracks you already have are marked **In Plex** and skipped.
- When only another version matches, such as a live recording, you are asked first.
- An artist's page shows how much of every album you own: all of it, 5 of 12 tracks, or none.

**Whole albums and artists**
- Right-click a track, album, playlist or artist and choose **Move to Downloads**. Repeats and songs in Plex are left out.

**Lists of songs**
- Import a CSV with **Import CSV** on Downloads, or drop the file there. Exports from Exportify, TuneMyMusic, Soundiiz, Shazam and Apple Music work, and so does any sheet with Title and Artist columns.
- Songs you already have are left out, links are used as they are, and the rest are looked up in the service chosen in Browse. What it found is listed by name before you download it, and anything it cannot find can be saved as a new CSV.
- A list may hold a whole library of up to 100,000 songs. Up to 10,000 new ones are taken at a time.

**Quality**
- One choice on Downloads for everything new: Best Available, Hi-Res Only or CD, whichever extension ends up with the song.
- Click the quality of a song in the queue to change it, or **Change Quality** for all that wait.

**Keeps going by itself**
- When a server fails, a song goes on with another downloader or service that has the same recording in your quality. If none works, it waits and tries again for up to three days, also after a restart.
- A banner tells which server is down. Songs that need you, such as one that no service has, are still marked as failed.
- **Keep Trying Until It Downloads** under **Settings > Queue** turns this off.

**In the background**
- Turn on **Keep Running in the Background** under **Settings > Queue**, and closing the window leaves NuudlTunes in the tray by the clock, still downloading.
- Click its icon to open it again, or right-click it to pause the queue or quit.

**Artists you follow**
- Follow an artist and new releases are collected for you while the app is open.
- The **Artists** page lists everyone you follow, with downloading new releases on or off for each of them. It is off until you turn it on.

**Updates**
- A popup tells you when a new version is out and what changed. One button downloads it, checks it and restarts the app.

**A new look**
- Covers first, tabs across the top, and seven styles to pick from under **Settings > Appearance**.
- An opening animation on the first start, which you can have at every start or skip with a click.

![The same library in six of the seven styles](docs/images/styles.png)

![The Downloads page, with a noodle as its progress bar](docs/images/downloads.png)

*The band and covers in these pictures are made up.*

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
