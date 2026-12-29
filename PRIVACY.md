# Privacy policy

_Last updated 30 December 2026_

This policy is also published at <https://clippet.cc/privacy>.

## The short version

- Clippet has no ads, no analytics, no tracking and no telemetry, and you don’t need an account. There’s an optional one, for friends, messages, posts and Clip Together.
- Your clips, screenshots, settings and logs stay on your computer. Clippet only sends a clip somewhere when you choose to: to your phone over your own network, to a Discord channel you’ve added, or in a post or message if you use the optional account.
- With an account, the server keeps what you put on your profile, post and write to friends and in group chats, and the emojis you make, until you delete it. You can hide the whole pond, which is what the community is called, get a copy of your data, or delete your account in **Settings → Account**.
- The app only goes online to post a clip to Discord, for the optional account and its pages, to load a theme from a link you’ve added, to load GIFs from links you gave it or from KLIPY once you’ve said yes to that, to send feedback you wrote, to download a speech model for captions when you click **Download**, or if you turn on update checks or click **Check for updates**. An update check asks GitHub for the list of releases and nothing else, and also asks clippet.cc for private betas if you entered a beta key. If you then click **Download and install**, it downloads that release from GitHub.
- If Discord is running, Clippet shows “Playing Clippet” in your Discord status, with what you’re clipping, such as the game, and a link to the website. Up to version 0.4.1, there’s one to GitHub too. It’s on by default, and you can turn it off in **Settings → General**.
- The webcam layer is off by default. If you turn it on, Clippet records your webcam while the replay buffer runs, on your computer only.
- The button overlay is off by default. If you turn it on, Clippet saves presses of the keys you picked with your clips, on your computer only. It isn’t a record of what you type.
- Noticing loud moments is off by default. If you turn it on, Clippet measures how loud voices are, on your computer only. Saving a clip with your voice is off by default too, and only remembers how the few words you teach it sound. Captions are made on your computer as well. Nobody else gets to hear anything.
- If you teach Clippet something to look out for on screen, it only checks its own recording for it, on your computer.
- The website sets no cookies, runs no analytics or tracking scripts, and loads nothing from other companies.

This policy covers the Clippet app for Linux and Windows, and the website and account server at **clippet.cc**. Clippet was called MimiClip until December 2026. It’s a free app by Mimi ([Mimiasfff on GitHub](https://github.com/Mimiasfff)). “I” and “me” below mean Mimi.

## The website

The website runs on the same server as the accounts. You can read all of it without telling it anything. Only three pages ask you for something: the one for making an account, the one for beta keys, and the form for reporting a clip.

- **No cookies.** The website sets none and stores nothing in your browser.
- **No analytics or tracking.** There are no tracking pixels, advertising scripts or visitor statistics.
- **Nothing from other companies.** Scripts, styles, fonts and pictures all come from the website itself, so opening a page doesn’t contact anybody else.
- **No visitor logs.** As with any website, your browser sends your IP address, what kind of browser it is and the page it wants. The server needs that to answer. It only remembers your IP address for up to a day, in memory, to stop floods and people guessing passwords, and doesn’t write it down. If a request fails because something is broken, the web server may note its address with the error.
- **Links to GitHub.** Downloads, release notes, guides and the bug tracker are hosted on GitHub. When you follow one of those links, GitHub’s [privacy statement](https://docs.github.com/site-policy/privacy-policies/github-general-privacy-statement) applies. The website tells your browser not to send GitHub the address of the page you came from.
- **The old addresses.** mimiclip.cc leads to the same server. mimiasfff.xyz only sends you on to clippet.cc. Cloudflare runs that one and may check that you’re human first, under its own [privacy policy](https://www.cloudflare.com/privacypolicy/).

## The Clippet app

### What it records

Clippet records your screen and the audio sources you choose, such as game audio, voice chat, your microphone and music, so you can save replays. Recording happens entirely on your computer, using GPU Screen Recorder or FFmpeg on Linux and FFmpeg on Windows.

- **The replay buffer** keeps only the most recent seconds or minutes, in memory or in the app’s cache folder, and keeps overwriting them. Nothing becomes a clip until you save one. Choosing **Quit** stops recording and clears the buffer.
- **On Wayland**, your desktop asks your permission before screen capture starts.
- **On a new Windows profile**, replay starts after the first encoder check and captures your main display, app audio and default microphone. Review **Settings → Audio** before playing, or turn off automatic recording in **Settings → General**.
- **Game detection** looks at the names of running programs on your computer to tell which game you’re playing, so clips can be sorted by game. On Windows it also looks for typical game files next to those programs, reads the lists of games that Windows, Steam, Epic Games, GOG, EA and Ubisoft keep on your computer, and reads the window title of Java programs to spot Minecraft. This happens on your computer and is never sent anywhere.
- **Streamer mode** hides names, messages and codes in Clippet while OBS or another streaming program is open. To notice that, Clippet looks at the names of running programs every few seconds. This happens on your computer, and the names are never kept or sent anywhere. Choose **Never** or **Always** in **Settings → General** and it doesn’t look.
- **When to record.** By default the replay buffer records the whole desktop whenever it’s on. If you choose **Clip games only** on the Clips page, or **Games only** in **Settings → Recording**, it starts when Clippet detects a game and stops a while after the game closes.
- **One window.** From version 0.4.3 on, you can also have only one window recorded. Recording starts when that window opens and ends when it closes, and you can still save its last seconds for a while after that. The sound is what you chose in **Settings → Audio**, so other programs can be heard, unless you turn on **Only this window’s sound**. To find the window, Clippet looks once a second at which windows are open and what their titles are, but only while **One window** is on or you’re picking a window. That list isn’t kept or sent anywhere. Only the program and the title of the window you picked are saved, in your settings file. On Wayland, your desktop shows you the windows instead, and Clippet doesn’t see them.
- **Full session recording** runs from when you press **Record full session** until you stop it, or it reaches a limit you set. If you turn on **Every game** next to it, it starts by itself with each game. The recording is saved with your clips.
- **Controller shortcuts** are off by default. If you turn them on in **Settings → Hotkeys**, Clippet reads your controller’s buttons to spot your shortcuts. For this, button presses aren’t stored or sent anywhere.
- **HDR monitors.** Clips recorded while your monitor is in HDR note how bright its normal white was, so their colours can be converted properly. Nothing else about your monitor is saved in them.
- **A note in each clip.** On Windows, clips say in their file details that they were recorded with Clippet, and at how many frames a second, so they play and export properly.

Screen recordings can capture anything on screen, including notifications, messages and other private information. Review a clip before you share it.

### Webcam layer

The webcam layer is **off by default**. If you turn on **Record my webcam with my clips** in **Settings → Recording** and choose a camera, Clippet records that camera, without sound, whenever the replay buffer is running. The camera’s light stays on while it records. Clippet never records the camera at any other time.

- **While it records**, Clippet keeps only the most recent camera video, a little longer than your replay, or everything since a session recording or its current file started, in the `webcam` folder in its cache folder, and keeps overwriting it. That folder is deleted about 20 seconds after the replay buffer stops, and when Clippet closes.
- **When you save a clip**, the matching part of the camera video is saved next to it, in a file with the same name ending in `.webcam`. Renaming or deleting the clip in Clippet does the same to its webcam file.
- **When you share or post a clip**, the webcam is only in it if it’s shown on that clip. You can hide it or move it in the editor.

### Button overlay

The button overlay is **off by default**. If you turn on **Save the buttons I press with my clips** in **Settings → Recording**, your clips can show what you pressed.

- **Only the keys you pick.** On Windows, Clippet checks the keys and mouse buttons you chose in the settings, plus Enter, Escape and your chat keys so it knows when you’re typing. It never looks at any other key. On Linux it only reads controllers.
- **Only in a game.** Keys are only checked while the replay buffer runs and the game is the window in front. On Linux, controller buttons are saved while a game is running.
- **Not in chat.** After you press a key that opens chat, nothing is kept until you press Enter or Escape, or stop typing for a while. You choose which keys open chat and how long that is.
- **It can’t see what a game asks for.** Clippet can’t tell when a game’s own sign-in screen wants a password, so turn the overlay off before you type one inside a game.
- **Where it’s kept.** The most recent presses are held in memory, or all of them since a session recording or its current file started. When you save a clip, the ones from that moment are saved next to it, in a file with the same name ending in `.buttons`. Renaming or deleting the clip in Clippet does the same to that file. They’re only in a clip you share if they’re shown on it.

### Automatic clips

Automatic clips are **off by default**. If you turn them on in **Settings → Automatic clips** and pick a game, Clippet saves a clip or adds a marker when something happens in it, like a goal or an ace. It only uses what Counter-Strike 2, Dota 2 and Rocket League officially share with apps on your own computer.

- **It stays on your computer.** The game tells Clippet over a connection that other devices can’t reach. Nothing about your matches is sent over the internet, unless you turn on [finding clips from your matches](#clips-from-your-matches). An automatic clip is only posted to Discord, or announced to your Clip Together friends, if you turn that on too.
- **What it reads:** things like kills, deaths, goals, round and match results, and which player is you. In Rocket League this includes the names of the players in your match, which are only used to tell what you and your team did. None of it is kept. Only the clip or marker is, along with the clip’s title, such as “Ace”, and a code for the match it’s from. The code doesn’t say anything by itself, but someone who has it could find out which match it was by trying one match after another.
- **What it changes in your games.** For Counter-Strike 2 and Dota 2 it adds one small settings file to the game’s folder, with Clippet’s address on your computer and a random code, which stops websites and other devices sending it made-up events. For Rocket League it turns on the game’s own stats setting. Turning the game off in Clippet, or using **Settings → Uninstall**, undoes this.
- **Your Rocket League name** is only stored, in your settings file, if you type it in.

### Things on screen

On Windows, you can teach Clippet something to look out for in any game, like the picture you get for a kill. It’s part of automatic clips, so it does nothing until you’ve turned those on and taught it something in **Settings → Automatic clips**.

- **What it looks at.** Only the recording that the replay buffer makes anyway, about one picture a second, and only the part you drew a box around. It doesn’t read or change anything in the game. Each picture is compared and thrown away. The last few where it found something stay in memory until you quit, so you can say when it was wrong.
- **What it keeps.** Small cut-outs of that part from your own clips, and from anything you click **Wrong** on, with the name and the game you gave it. The file is locked to your Windows account.
- **Nothing is sent.** The cut-outs stay on your computer. They aren’t part of your account or of a setup you share, and **Forget it** deletes them.

### Loud moments

This is **off by default**. If you turn on **Notice when someone shouts or laughs out loud** in **Settings → Automatic clips**, Clippet saves a clip or adds a marker when a voice gets much louder than normal.

- **It only measures loudness.** While the replay buffer runs, Clippet measures how loud your microphone and your voice chat are, many times a second. It doesn’t listen for words.
- **Nothing is kept or sent.** The numbers are held in memory for a moment and then thrown away. Only the clip or marker stays.
- **You choose who counts.** You can switch off your microphone, your friends’ voices, or both.

### Clip by voice

This is **off by default**. If you turn on **Save a clip when I say my words** in **Settings → Hotkeys** and teach Clippet a few words, saying them works like pressing a key.

- **What it listens to.** Only your microphone, and only while the replay buffer runs. Clippet compares how the last moments sounded with how your words sound. It doesn’t understand or write down what you say, it isn’t used to tell who is speaking, and what it hears is thrown away right after.
- **What it keeps.** The pattern of how your words sounded each time you taught them, as a list of numbers. It isn’t a recording. On Windows, the file is locked to your Windows account.
- **Nothing is sent.** The pattern stays on your computer. It isn’t part of your account or of a setup you share, and **Forget my words** deletes it.

### Captions

If you add captions to a clip, Clippet listens to that clip on your computer and writes down what’s said. The clip and the words aren’t sent anywhere for it.

- **The speech model.** Listening needs a file that Clippet doesn’t come with. When you click **Download**, it comes from Hugging Face, which receives your IP address and a label saying the request comes from Clippet, under its [privacy policy](https://huggingface.co/privacy). Clippet checks the file before using it. It never downloads one by itself.
- **Where they’re kept.** Captions are saved next to the clip, in a file with the same name ending in `.captions`. Renaming or deleting the clip in Clippet does the same to that file. They’re only in a clip you share if they’re shown on it.

### Where your data is stored

Everything Clippet creates stays on your computer, apart from what you share with the optional account described below:

| What | Linux | Windows |
| --- | --- | --- |
| Clips, recordings, screenshots and exports, and the webcam, button and caption files saved with clips | `~/Videos/Clippet/` | **Videos → Clippet** |
| Settings, your own themes and presets, the emojis you used last, any Discord webhook links and beta key you add, the last few copies from before an update, and your sign-ins, and passwords you ask Clippet to save, if you use an account | `~/.config/clippet/` | `%APPDATA%\clippet` |
| Library details, such as favourites and markers, pictures you add to clips, your GIF library, a montage you’re working on, up to when you’ve sorted your clips, the last day you didn’t want to see clips from earlier years, posts that wait for your game to close, codes for matches you were in, how your words for **Clip by voice** sound, cut-outs of the **Things on screen** you taught it, speech models for captions, and which settings are new to you | `~/.local/share/clippet/` | `%APPDATA%\clippet` |
| Thumbnails, cache, the replay and webcam buffers, pictures from the pond you’ve looked at, themes from links, and short-lived copies made for your phone, Discord, a post or a message | `~/.cache/clippet/` | `%LOCALAPPDATA%\clippet` |
| Logs | `~/.cache/clippet/logs/` | `%LOCALAPPDATA%\clippet\logs` |

If you had MimiClip before, Clippet gives its folders the new names when it first opens, and your clips stay in the folder they’re in. If a folder can’t be renamed, Clippet keeps using the old one.

I can’t see, access or recover any of it. To delete your data, use **Settings → Uninstall**, which removes Clippet and its folders and can also delete your clips, or delete these folders yourself. Uninstalling with Setup’s own uninstaller leaves your clips and settings in place, and anything automatic clips added to your games, so turn those off first.

### Logs

Clippet keeps a log of what the app does, so problems can be tracked down. It’s written to `current.log` in the logs folder above. On each launch, and whenever it reaches 1 MB, the old log becomes `previous.log` and the one before that is deleted.

- **What’s in it:** times, settings, capture resolution, encoder checks, audio routing, when automatic clips and markers are made, whether Clip Together is connected and how many friends a clip reached, whether saves, exports, imports, updates and Discord posts worked, error types and, while recording, buffer size and how much of your CPU and graphics card Clippet uses. Encoder names can show your GPU brand.
- **What’s left out:** captured video and audio, webcam video, game titles, clip names and paths, window titles, network addresses, Discord webhook links, account and group names, button presses and raw FFmpeg commands. Any message that looks like a file path, email address or token is replaced with “[private detail omitted]”.
- **Exporting:** **Export log** in the log terminal saves a copy wherever you choose. On Windows you can tick **Include system specs for this export** to add your Windows version, CPU, RAM, graphics cards, driver versions and display modes to that one file. It never includes your account name, computer name, serial numbers or network address, and the box is unticked again next time.

Clippet never uploads a log. If you share one, for example in a GitHub issue, read it first.

### Update checks

Update checks are **off by default**. If you turn on **Check for updates when Clippet starts** in **Settings → Updates**, Clippet checks at most once a day. From version 0.4.3 on, it asks you once whether it may, and only a yes turns this on. Clippet also checks when you click **Check for updates** or **Get the update**. Clippet never downloads or installs an update unless you click **Download and install**.

A check asks GitHub’s public API for the list of Clippet releases. GitHub receives your IP address and a label saying the request comes from a Clippet update check. No clips, settings, usage information or identifiers are sent. Clippet only remembers when it last checked, which newer versions it found and which one you skipped or hid the banner for. That stays in your settings file, and it’s how Clippet can point out an update.

If you click **Download and install**, Clippet downloads the new version’s files from the release on GitHub: the Windows installer or portable ZIP, or the Linux download. GitHub receives your IP address and a label saying the request comes from the Clippet updater. Clippet checks the download against the release’s list of checksums before installing it. From version 0.4.2 on, it also checks that this list is signed with its own key. It keeps the download in its cache folder only until it’s installed, and sends nothing about you or your clips. It also notes the new version number there until it opens again, so it can tell you whether the update worked.

### Private betas

Some early versions are private. If you were given a beta key, you can enter it at clippet.cc/beta or in **Settings → Updates**. Clippet then keeps it in your settings file and sends it to clippet.cc when it checks for updates and when you download a beta. Press **Remove** to stop that.

- **What the server gets:** the key and your IP address, as with any website. It only remembers the address for up to a day, in memory, to stop people guessing keys or loading far too much.
- **What it keeps:** a scrambled copy of the key with its last four characters, when I made it, who I made it for, how often it downloaded the newest beta, and whether it was used to make an account, but not which one. It keeps nothing about your computer. Ask me, and I’ll delete all of it.

### Feedback

**Feedback** at the bottom of the sidebar, and **Settings → About**, send what you write to clippet.cc, where I read it. It’s only sent when you press **Send**.

- **What’s sent:** your words, and whether it’s a problem, an idea or something else. If you leave **Add these details about Clippet and this PC** on, your Clippet version, your Windows version or Linux system, your graphics cards with their driver versions, and the size and frame rate you record at go along. The window shows you exactly what that is.
- **Your name** only goes along if you’re signed in and leave **Send it with my account** on. Then I can answer you in Clippet. Otherwise nobody can tell who sent it.
- **How long it’s kept:** until a year after I’m done with it. Feedback you sent with your account is deleted together with your account.

### Discord status

This is **on by default**. When the Discord app is running on your computer, Clippet asks it to show “Playing Clippet” in your status. The status says whether you’re browsing clips, clipping or editing a clip. While the replay buffer runs, it names what Clippet is clipping: the game it detects, such as “Clipping VALORANT”, or “Clipping Desktop” when it doesn’t detect one. The status also shows how long Clippet has been open, and has a button to the Clippet website. Up to version 0.4.1, it has one to GitHub too.

Clippet sends this only to the Discord app on your own computer, not over the internet itself. Discord then shows it to people who can see your status, under Discord’s [privacy policy](https://discord.com/privacy). Apart from the name of the game you’re clipping, Clippet doesn’t tell Discord anything about your clips, your games or anything else.

To stop it, turn off **Show “Playing Clippet” in my Discord status** in **Settings → General**. The status disappears straight away, and also whenever you quit Clippet.

### Sharing clips

**Make a Discord copy**, copying and drag and drop all create files on your computer. Once you send a clip to Discord, a browser or anywhere else yourself, that service’s privacy policy covers it.

If **Mic noise removal** is on, Clippet cleans up the mic track on your computer while it makes a copy. Nothing is sent anywhere for it.

Montages, all angles in one video and smaller copies are made on your computer too. If you use a friend’s clip from the pond in one, Clippet loads that clip into its cache folder first.

### Send to phone

**Send to phone** shows a QR code for a link on your own network. Your phone loads the clip straight from your computer over Wi-Fi or a cable, so nothing goes through the internet or any other company.

- **One clip, for a short time.** The link only works for the clip you chose, contains a long random code that can’t be guessed, and stops working when you close the window or after 15 minutes. You can change the time in **Settings → Sharing**.
- **Anyone on the same network who has the link** can watch and download the clip while it works, so only use it on networks you trust.
- **Phone-friendly copies.** If a phone can’t play the clip as it is, Clippet makes a copy in its cache folder and deletes it when the window closes.
- **Finding the address.** Clippet asks your computer which network address it uses, to put it in the link. This sends nothing.
- **On Windows**, Windows Firewall may ask whether Clippet can use your network the first time. Your phone can only connect if you allow it.

To hide it, turn off **Offer “Send to phone” on clips** in **Settings → Sharing**.

### Post to Discord

Posting to Discord sends a clip over the internet, and only to channels you add yourself.

- **Adding a channel.** You paste a webhook link that you create in Discord, under **Server Settings → Integrations → Webhooks**. Clippet only accepts links to Discord, and asks Discord about the link once to show which channel it posts to.
- **What a post sends.** The video, the message you set, which is the clip’s title unless you change it and can also include the game, date and length, and the name to post under if you set one. Posts never ping anyone. If the clip is too big for the channel, or in a format some people can’t play, Clippet first makes a suitable copy in its cache folder, and deletes it after posting.
- **Automatic posting** is off for every channel. If you turn on **Post every new clip here automatically**, each new clip you save is posted to that channel without asking.
- **Who sees it.** Discord receives your IP address and a label saying the request comes from Clippet. It shows the post to everyone who can see that channel, under Discord’s [privacy policy](https://discord.com/privacy). To remove a post, delete it in Discord.
- **The webhook link** is stored in your settings file. Anyone who has it can post in that channel, so don’t share your settings file. Clippet never writes the link to its logs. To remove it, delete the channel in **Settings → Sharing**, and delete the webhook in Discord if you no longer need it.

### Themes

A theme can only change how Clippet looks. It can’t run anything, read your files or load anything from the internet. Themes you build or add are files on your computer.

- **Themes from links.** If you add a link in **Settings → Themes → Links**, Clippet loads the theme from that website and keeps a copy. The website sees your IP address and a label saying the request comes from Clippet, as with any download. For themes you’ve switched on, Clippet looks for a newer version when it starts, at most every 12 hours. You can turn that off below your links.
- **Posting a theme.** The whole file goes, including the name you put under **Made by** and any notes you wrote in it, and one picture if the theme uses your own. Fonts and other pictures stay on your computer.

### Sharing your setup

**Settings → Sharing → Your setup** saves your theme, including the theme files you’re using, your shortcuts and other choices to a file you can give to friends. You pick which parts go in. It never contains your Discord links, account, folders, devices, pictures, game files or the window you record. Clippet doesn’t send the file anywhere, unless you post your setup in the pond yourself.

When you open someone else’s setup, Clippet shows every change first. A setup can’t turn on your webcam, the button overlay, posting, clip clean-up, making old clips smaller or automatic clips.

### Optional account

Clippet does everything except **The pond**, its community, and Clip Together without an account. If you don’t make one, the only thing the server gets, apart from a beta key if you entered one, is the question whether new accounts are open, when you open **The pond** or **Settings → Account**. It says nothing about you, but the server sees your IP address, as with any website. You can hide all of it by turning off **Use the pond and Clip Together** in **Settings → Account**.

- **Making one**, in the app or at clippet.cc, takes a username, a password, and the month and year you were born. You have to be at least 13. The server only keeps the month you turn 18, so it can start under-18s with a more private profile.
- **Your password never leaves your computer.** The app, or the sign-up page in your browser, turns it into a scrambled key (PBKDF2-SHA256 with 600,000 rounds) and sends that. The server scrambles it again, with a random value for each account and a secret key, and only keeps the result, so I can’t read your password. If you forget it, you can set a new one with one of the recovery codes you got when you signed up, or through an email address on your account.
- **Saving your password** is up to you. If you tick **Save my password on this computer**, Clippet keeps the scrambled key in your settings folder, not the password itself. It’s locked the same way as your sign-in. Anyone who can use your computer account can sign in with it, so don’t tick it on a computer you share. **Forget password** on the sign-in page deletes it.
- **Your user ID** is a number the server gives you. You can pick your own instead. Anyone can use your ID to find you.
- **Two-step sign-in** is optional. You can use any authenticator app, Windows Hello, or codes by email. The key for your authenticator app is stored encrypted, and recovery codes are stored scrambled.
- **With Windows Hello**, your face, fingerprint and PIN stay in Windows, and Clippet never sees them. The server only gets a public key that Windows makes for this, and keeps it with the PC it belongs to and when it was last used.
- **Up to 2 accounts on one PC.** To check that, Clippet sends a number when you make an account or sign in. It’s worked out from the ID that Windows or Linux gave your system, and scrambled on your computer first. The server scrambles it again, and keeps the result with your account and your sign-ins. The number says nothing about your PC, and is only used for this and for Windows Hello. A browser doesn’t send one, so an account you make at clippet.cc counts for the first PC you sign in on.
- **An email address** is optional. It’s stored encrypted, and only used to reset a forgotten password, to send you sign-in codes if you turn that on, and to warn you about security changes or when someone gets your two-step code wrong three times. There are no newsletters. Emails go through a mail service, which I’ll name here before email is switched on.
- **What else the server keeps:** when you made the account, whether you’re signed in on Windows or Linux and when that sign-in was last used, your friends, friend requests and blocks, the nicknames and notes you write about people, your Clip Together groups with their names, members and join codes, the emojis you made or added, and the choices you make about who can reach you. A sign-in is deleted after 90 days without use.
- **The sign-up page** doesn’t keep you signed in, and nothing you type there is stored in your browser.
- **Your IP address** reaches the server when the app talks to it, too. As on the website, it’s only remembered for up to a day, in memory, to stop people guessing passwords, making lots of accounts or loading far too much. That includes how much was loaded from it that day. There are no request logs, and the server only writes down how much everybody together loaded each day.
- **Where it runs.** On the server the website is on, too. I rent it from Webdock in Denmark, under its [privacy policy](https://webdock.io/en/docs/legal/privacy-policy). It makes an encrypted backup every night and keeps the last 14, so things you delete are gone from the backups about two weeks later. Pictures and clips aren’t in the backups.
- **On your computer**, your sign-in is saved in your settings folder, and so are those of other accounts you switch between. Windows locks them to your Windows account, and on Linux only your user can read them. Pictures and clips you’ve looked at in the pond are kept in the cache folder, up to a size you choose in **Settings → Account**.
- **Getting a copy.** **Settings → Account → Your data** saves everything the server has about you to a file.
- **Deleting it.** **Settings → Account → Delete account** removes your account, profile, posts, pictures, clips, emojis, likes, comments, friends and sign-ins from the server straight away, and your chats for both people. What you sent in group chats goes too. A group you own passes to another member, or is deleted if you were the last one. An ID you picked stays reserved, so nobody else can pretend to be you, but nothing links it to you any more. What reports say, and orders you paid for, are kept as described below.
- **Other servers.** You can enter the address of an account server someone else runs. Then they receive all of this instead of me, so only use one you trust.

### Your profile

Your display name starts as your username. Everything else on your profile is optional. The server keeps the details you add, including pronouns, text about you, pictures, colours, status, the words people see while you type, games and links to your other accounts.

When you’re signed in, Clippet can load your profile for the sidebar as soon as it connects for live updates. Your name and picture may be visible when you share your screen. To hide them in the sidebar, turn off **Show my name and profile picture in the sidebar** in **Settings → Account → Looks**. This only changes the sidebar on this device.

- **Who sees it.** Your ID, name, picture and colours can be seen by anyone with an account. You choose whether the rest is for everyone or only your friends, and each link can be for friends only. Under-18s start with friends only, and can’t be found by name until they turn that on.
- **New accounts.** For your account’s first 14 days, a tadpole badge next to your name shows everyone who sees you that you’re new. You can’t hide it, and it goes by itself.
- **Top 5 most played games.** To find your games, Clippet reads Steam’s own files on your computer: which games each Steam account used there has played, and for how long. It also looks at which games are installed, from Steam and other stores, and which games your clips are from. It only does this on your computer, when you click **Find my games** or **Add a game**. The names of your Steam accounts are only shown to you, and are never sent. Only the games you add are sent, with the hours, words and picture shown next to them.
- **Badges.** Some badges, such as pride flags, can say something personal about you, like who you love, your gender or where you’re from. You only have them if you pick them yourself, and only your friends see them unless you choose everyone. Clippet shows them and uses them for nothing else. When you take one off, it’s removed from the server.
- **Local time.** Your local time is only shown if you turn it on, for your friends or for everyone. Clippet then sends how many minutes you’re ahead of or behind UTC, worked out from your computer’s clock, and never where you are. Turning it off removes it from the server.
- **Being online.** While you’re connected, friends can see that you’re online. You can appear invisible, or turn this off for good.

### Posts and messages

Nothing is ever posted by itself. A clip, screenshot, theme, setup or config only goes to the server when you press **Post** or send it in a message. A picture you paste or a file you drop into a chat stays on your computer until you send the message, and its file name isn’t sent.

- **What a post sends:** the file, a small preview picture, the title, the description and the game’s name if you leave it in. You choose who can see it: everyone, your friends, anyone with its code, or only you. Unless you choose otherwise, a clip goes up as a smaller copy that’s made on your computer.
- **Posts can wait for your game.** If you press **Post** while a game is open, the post stays on your computer until you’ve closed the game, and then goes up. You can take it back until then, or turn waiting off.
- **Hidden details are removed.** Photos and videos can say where they were taken. The server strips details like that before anyone else can load them.
- **Watch links.** You can make a link for a clip you post. Anyone who has it can watch and download the clip in a browser or in Discord, without an account. The page shows your display name, the title, the description, the game and the date, and asks search engines not to list it. The server sees the IP addresses of people who watch, as with any website, but doesn’t keep them. It only keeps how much all watch links together sent each day. The link stops working when you switch it off, delete the clip or make it private. A preview that Discord or another site made can stay there longer.
- **Likes and comments.** Everyone who can see a post can see its comments, and how many people liked it. Only you see who liked your posts. You choose for each post whether everyone, your friends or nobody can comment, and you can delete any comment on your posts. The list of what’s new on them goes back 60 days.
- **Clips nobody opens are removed.** After 14 days, a posted clip is deleted from the server if nobody else opened, liked or commented on it. Clippet reminds you 3 days before, and you can keep it. The server only remembers that somebody opened a clip, not who. The file on your computer stays.
- **Messages** are stored encrypted on the server, but they aren’t end-to-end encrypted. The server has the key, so I could technically read them. My moderators and I only look at messages that someone reported. Deleting a message removes it for everyone in the chat.
- **Replies.** When you reply to a message, the server notes which one you answered. Your reply then shows the start of it to everyone in the chat who can see that message. If the message is deleted, its words disappear from your reply too.
- **Typing.** While you write in a chat, the people in it can see that you’re typing, with the words and emojis you picked for it on your profile. Clippet only tells the server that you’re typing, never what, and the server passes that on without storing it. To stop it, turn off **Let people see that I’m typing to them** in **Settings → Account**. Nobody sees it while you appear invisible.
- **Asking for a clip.** You can ask a friend or a group chat for their clip of a moment. The question says when that was and how many seconds it lasted, and is stored encrypted, like any message. Clippet then looks for the clip on your friend’s own computer. Nothing is sent back until they press a button, and then only the part around that moment goes into the chat.
- **Group chats.** Everyone in a group can read what’s written there and see who’s in it, also people you aren’t friends with. New people only see messages from when they joined, unless the group’s owner lets them read older ones. The owner can delete messages and remove people. When you leave, what you wrote stays, unless you choose to delete it too. Only friends can invite you, and you can turn that off or let them add you without asking. The server keeps the group’s name, picture, members and open invites. The name is stored encrypted, like messages.
- **Read receipts** tell a friend that you’ve seen their message. You can turn them off.
- **Links** in messages and profiles are never opened or previewed by themselves. Clippet asks first and shows where a link goes. Only GIFs from KLIPY load by themselves, once you’ve said yes to that.
- **Your GIF library** stays on your computer. A GIF you send from it goes to the server, like any picture. If you bring over GIFs from Discord, Clippet looks for GIF links in the file you choose or the text you paste. That happens on your computer, and it keeps nothing else from it. It then loads each GIF from the website it’s on, such as Tenor, GIPHY or Discord, which sees your IP address and a label saying the request comes from Clippet.
- **GIFs from KLIPY.** KLIPY is a company with a big collection of GIFs. Clippet can search it once I’ve switched that on, and asks you before it does. If you say yes, KLIPY receives what you search for, which GIFs you send, your IP address and a label saying the request comes from Clippet. It also sees your IP address when a GIF from there shows up in your chats. Under its [privacy policy](https://klipy.com/support/privacy-policy), it can use that for ads, too. It doesn’t get your name, your account or your messages. You can switch it off again in **Settings → Account**.
- **Custom emojis** are pictures you add yourself. They’re stored on the server, and everyone who sees a message, comment, post or profile with one of them sees the picture. That includes people who open a watch link. If you share one, everyone with an account can find it on the **Emojis** page, with your name, and add it to their own. You see how many people did, but not who. When you delete an emoji, it’s gone for everyone, also from old messages. Which emojis a message uses is stored encrypted, like the message.
- **Reports.** When you report a person, a post, a comment, a message or an emoji, the server keeps an encrypted copy of it for me and my moderators, and notes which custom emojis were in it. For a message, that includes up to five messages before it. We see who sent a report, but the person isn’t told. A clip with a watch link can also be reported without an account, and then nobody can tell who did it. The copy is deleted a year after the report is closed.
- **Moderators** are people I pick to help with reports. They have to be 18 or older. They see what everyone can see, what was reported, when someone joined and what was decided about them before. If you’ve been reported, they also see the parts of your profile that are only for friends, except your badges. They never see your other messages, your email address, or posts that aren’t for everyone and weren’t reported.
- **Breaking the rules** can get a post, comment, message or emoji removed, parts of your profile cleared, an ID you picked taken away, or your account suspended or deleted. Unless the account is gone, Clippet tells you why, and you can answer in the app. What was decided, why and by whom is kept for a year. I may have to give information to the police or a court when the law requires it.

### Clips from your matches

Clippet can show you clips that other people posted from matches you were in, and show your clips to them. Both are **off by default**, and work with Counter-Strike 2, Dota 2 and Rocket League.

- **Finding clips you’re in.** If you turn on **Show me clips from my matches** in **Settings → Account**, Clippet remembers a code for each match you play, for 30 days and only on your computer. To look for clips, it sends those codes to the server, which compares them with posted clips and keeps none of them. Turning it off deletes the codes.
- **Letting people find yours.** A clip only gets the code of its match on the server if you post it to everyone and leave **Let people from this match find it** ticked. The code is deleted together with the post.
- **What a code is.** It’s worked out from the number the game gives a match. Counter-Strike 2 has no such number, so there it’s the map, the mode, who won the first 8 rounds and the hour. Codes are scrambled, so one doesn’t say which match it was or who played. Whoever runs the server could still find that out by trying one match after another. That’s why the server scrambles each code again with a secret key before it keeps it, so its database alone isn’t enough.
- **Names.** Nobody’s name shows up on a clip by itself. Someone who was in the match can click **That’s me**, and you decide whether their name shows. You can also tag your friends, and then they decide. Both of you can take a name off again at any time.

### Paying

Your first custom ID is free, and you get another free change every 4 months. Changing it more often costs money. So does room for more than 20 custom emojis, which you pay for by the month, once I’ve switched that on. Nothing else in Clippet costs anything.

- **Stripe takes the payment** on its own page, in your browser, under its [privacy policy](https://stripe.com/privacy). Your card details go to Stripe and never reach Clippet or me.
- **Stripe gets from the server** a random order number, the price and what you’re buying. For a user ID, that’s the ID itself. It doesn’t get your username.
- **Monthly payments** go on until you stop them, in Clippet or with the link in Stripe’s emails. If you delete your account, they stop straight away.
- **The server keeps** which ID you bought, when, the price, and whether it was paid or refunded. For a monthly payment, it keeps when it began, the price, how long it’s paid for, whether you’ve stopped it, and the numbers Stripe gave to it and to you as a customer. I have to keep records of sales for tax, so paid orders stay after you delete your account, without your account attached.

### Clip Together

Clip Together needs an account, and stays **off until you make or join a group**. When you save a clip, Clippet tells the server, which tells the friends in your groups who have it on, and their Clippet saves a clip of their own.

- **What’s sent:** your username, your groups and how many seconds the clip is. Never video, sound, what you’re playing or a clip’s name. The server passes it on and doesn’t store it.
- **While it’s on**, Clippet stays connected to the server, and the others in your groups can see that you’re there.
- **Who was with you.** Clippet notes on your computer which friends were connected when you saved a clip, so it can offer them first when you ask for their clip. It stops when you turn off asking in **Settings → Clip Together**.
- **Clips a friend starts** are saved on your computer like any other, and nobody else gets them. You can mute people, switch off single groups, only allow it while you’re in a game, turn off either direction, or turn all of it off in **Settings → Clip Together**.

### Importing clips from other apps

**Settings → Import** brings in clips from other clipping apps on your computer, such as Medal, SteelSeries Moments, NVIDIA, AMD and OBS Studio. To find them, Clippet looks in the folders those apps save to by default, reads the recording folder from OBS Studio’s profile settings, and looks in any folder you add. Importing copies clips into your Clippet folder and leaves the originals where they are, unless you choose to move them, or to put the old ones in the trash once every copy has been compared with its original.

**Tell me in the library when clips from other apps are found** is on by default. It makes Clippet look in those folders when it starts, and only tells you what it found. All of this happens on your computer, and nothing is sent anywhere.

## Children

Clippet isn’t aimed at children and doesn’t knowingly collect information from them. You have to be at least 13 to make an account. Under 18, only friends can message you, invite you to a group chat, comment on your posts, or see your local time and the badges you pick. Adults and under-18s can only join the same group chat if they’re friends. Clips from your matches only come from friends then, and only friends see your name on a clip. Under 18, your profile also starts out for friends only.

## Changes to this policy

If Clippet or the website starts handling data differently, I’ll update this policy and the date at the top. From version 0.4.2 on, Clippet also shows a banner that says what’s different, until you close it. You can see every past version in this file’s history.

## Contact

For privacy questions, email [enquires@clippet.cc](mailto:enquires@clippet.cc). Cloudflare forwards it to my own inbox, and I only use what you send to answer you. For bugs, [open an issue on GitHub](https://github.com/Mimiasfff/Mimi-Clips/issues/new/choose). Issues are public, so don’t include personal information, clips or logs that show private details. If you’ve found a security problem, please email me instead.
