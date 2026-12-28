# Changes

The section of a version is shown in the app when it offers the update.

## 1.7.1

- The opening animation plays at every start; click to skip it, or turn Opening Animation at Every Start off in Settings > Appearance

## 1.7.0

- When no link leads to a song, it is searched for by title and artist on Tidal, Deezer, Qobuz and Amazon Music, and taken only if both match
- When a server or a link finder asks for a break, songs go on without it instead of waiting or failing; it is left alone for as long as it says
- With Keep Trying Until It Downloads on, songs no longer wait for you to choose a service: Service After Resolving starts out as Automatic
- Songs that failed before are picked up again if there is something left to try, such as those that no link was found for
- A song that nothing has now says which extensions were asked

## 1.6.0

- Downloads keep trying by themselves: when a server fails, a song goes on with another downloader, then with another service that has the same recording in your quality
- A server that fails song after song is left alone for a while instead of failing the whole queue
- When nothing works, songs wait and try again, for up to three days and also after a restart; a banner says which server is down and has a Try Now button
- Songs that failed earlier because of a server are picked up again
- A server that asks for fewer requests gets that; its songs wait as long as it says
- All of this is one switch, Keep Trying Until It Downloads in Settings > Queue, which is on from the start

## 1.5.1

- The opening animation waits until the window is in front, so it no longer plays behind another one; it plays once more after this update
- It also plays when you start NuudlTunes while it waits in the tray, if it is set to play at every start
- Only a click, Escape, Enter or Space skips it, and not in its first half second
- After Update and Restart, the new version comes up in front

## 1.5.0

- An opening animation on the first start: a noodle plays as a sound wave and rolls up into the logo; click or press a key to skip it
- Play it again, or have it at every start, in Settings > Appearance

## 1.4.0

- Run in the background: turn on Keep Running in the Background in Settings > Queue, and closing the window leaves NuudlTunes in the tray by the clock, still downloading
- Closing the window while songs are downloading now offers the same for once, with Run in Background
- The tray icon tells how many songs are done; click it to open the window, or right-click it to pause the queue or quit
- Starting NuudlTunes again brings up the window that is already there

## 1.3.1

- Downloads go on while the window is minimized; before, the next song waited until the window was opened again
- The same goes for retries, scheduled queues, CSV imports, followed artists and the player's next track

## 1.3.0

- Choose the quality of new downloads in one place on Downloads: Best Available, Hi-Res Only or CD
- Change the quality of any song in the queue, or of all that wait; a song that is downloading starts over
- Best Available takes CD where a service has nothing higher, instead of failing

## 1.2.0

- Songs in the link box are listed by name and cover before you download them, and can be taken out one by one
- Show Skipped lists the songs an import left out and where you have them
- Lists of up to 100,000 songs, of which up to 10,000 may be new
- An import finds songs that a service lists under another name with theirs in brackets

## 1.1.0

- Import a CSV list of songs, such as a playlist export, with the Import CSV button on Downloads or by dropping the file there
- New downloads no longer wait behind an old pause that nothing showed, and paused songs now say so
- Queued songs show their name and cover instead of a link
- The Plex question says how many songs were found and which are new
- Long queues stay fast

## 1.0.0

The first release: a reskinned Flacora 1.1.0 with quality-of-life improvements.

- Connect a Plex music library to mark and skip songs you already have
- See how much of each album is in Plex on an artist's page
- Right-click a track, album, playlist or artist to move all of it to Downloads
- Follow artists and collect their new releases, or download them automatically
- Get a popup when a new version is out, and update with one button
- Pick from seven styles, with album art first
- Bring over settings, library, queue and extensions from Flacora on the first start
