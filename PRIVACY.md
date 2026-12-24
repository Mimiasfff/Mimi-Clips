# Privacy policy

_Last updated 24 December 2026_

This policy is also published at <https://mimiasfff.xyz/privacy>.

## The short version

- MimiClip has no ads, no analytics, no tracking and no telemetry, and you don’t need an account. There’s an optional one, for friends, messages, posts and Clip Together.
- Your clips, screenshots, settings and logs stay on your computer. MimiClip only sends a clip somewhere when you choose to: to your phone over your own network, to a Discord channel you’ve added, or in a post or message if you use the optional account.
- With an account, the server keeps what you put on your profile, post and write to friends and in group chats, until you delete it. You can hide the whole community, get a copy of your data, or delete your account in **Settings → Account**.
- The app only goes online to post a clip to Discord, for the optional account and its pages, or if you turn on update checks or click **Check for updates**. An update check asks GitHub for the list of releases and nothing else, and also asks mimiclip.cc for private betas if you entered a beta key. If you then click **Download and install**, it downloads that release from GitHub.
- If Discord is running, MimiClip shows “Playing MimiClip” in your Discord status, with what you’re clipping, such as the game, and links to the website and GitHub. It’s on by default, and you can turn it off in **Settings → General**.
- The webcam layer is off by default. If you turn it on, MimiClip records your webcam while the replay buffer runs, on your computer only.
- The button overlay is off by default. If you turn it on, MimiClip saves presses of the keys you picked with your clips, on your computer only. It isn’t a record of what you type.
- The website has no tracking or advertising cookies and runs no tracking scripts. Cloudflare hosts it and runs a quick “Verifying you are human” check, which stores one security cookie.

This policy covers the MimiClip website at **mimiasfff.xyz**, the MimiClip app for Linux and Windows, and the account server at **mimiclip.cc**. MimiClip is a free, open-source project run by Mimi ([Mimiasfff on GitHub](https://github.com/Mimiasfff)). “I” and “me” below mean Mimi.

## The website

The website is a set of static pages. It has no sign-up, no forms and no comments, and it doesn’t ask you for any information.

- **No tracking cookies.** The site itself stores nothing in your browser. The only cookie is Cloudflare’s security cookie, described below.
- **No analytics or tracking.** There are no tracking pixels, advertising scripts or third-party analytics.
- **No third-party content.** The site’s scripts, styles, fonts and images all come from the website itself. Apart from Cloudflare, which hosts and protects the site, loading it doesn’t contact any other company.

**Security check.** To keep automated bots out, Cloudflare may show a “Verifying you are human” check before the site loads. The check runs Cloudflare’s own code, which looks at technical signals from your browser and connection. Sometimes it asks you to tick a box. When you pass, Cloudflare stores a cookie called `cf_clearance` so you aren’t asked again for a while. It is needed for security, isn’t used for advertising or to track you on other sites, and expires automatically. Cloudflare handles the check under its [privacy policy](https://www.cloudflare.com/privacypolicy/) and [cookie policy](https://www.cloudflare.com/cookie-policy/).

**Hosting.** The site is hosted by Cloudflare. As with any website, your browser sends technical information when it loads a page: your IP address, your browser and device type, the page you asked for and the time. Cloudflare uses this to deliver the site and protect it from attacks, and may keep short-lived logs under its own [privacy policy](https://www.cloudflare.com/privacypolicy/). Basic request information may be visible to me in Cloudflare’s dashboard for troubleshooting. I don’t use it to identify you, build profiles or track you across sites.

**Links to GitHub.** Downloads, release notes, guides and the bug tracker are hosted on GitHub. When you follow one of those links, GitHub’s [privacy statement](https://docs.github.com/site-policy/privacy-policies/github-general-privacy-statement) applies. The website tells your browser not to send GitHub the address of the page you came from.

## The MimiClip app

### What it records

MimiClip records your screen and the audio sources you choose, such as game audio, voice chat, your microphone and music, so you can save replays. Recording happens entirely on your computer, using GPU Screen Recorder or FFmpeg on Linux and FFmpeg on Windows.

- **The replay buffer** keeps only the most recent seconds or minutes, in memory or in the app’s cache folder, and keeps overwriting them. Nothing becomes a clip until you save one. Choosing **Quit** stops recording and clears the buffer.
- **On Wayland**, your desktop asks your permission before screen capture starts.
- **On a new Windows profile**, replay starts after the first encoder check and captures your main display, app audio and default microphone. Review **Settings → Audio** before playing, or turn off automatic recording in **Settings → General**.
- **Game detection** looks at the names of running programs on your computer to tell which game you’re playing, so clips can be sorted by game. On Windows it also looks for typical game files next to those programs, reads the lists of games that Windows, Steam, Epic Games, GOG, EA and Ubisoft keep on your computer, and reads the window title of Java programs to spot Minecraft. This happens on your computer and is never sent anywhere.
- **When to record.** By default the replay buffer records the whole desktop whenever it’s on. If you choose **Clip games only** on the Clips page, or **Games only** in **Settings → Recording**, it starts when MimiClip detects a game and stops a while after the game closes.
- **Full session recording** runs from when you press **Record full session** until you stop it, or it reaches a limit you set. If you turn on **Every game** next to it, it starts by itself with each game. The recording is saved with your clips.
- **Controller shortcuts** are off by default. If you turn them on in **Settings → Hotkeys**, MimiClip reads your controller’s buttons to spot your shortcuts. For this, button presses aren’t stored or sent anywhere.
- **HDR monitors.** Clips recorded while your monitor is in HDR note how bright its normal white was, so their colours can be converted properly. Nothing else about your monitor is saved in them.
- **A note in each clip.** On Windows, clips say in their file details that they were recorded with MimiClip, and at how many frames a second, so they play and export properly.

Screen recordings can capture anything on screen, including notifications, messages and other private information. Review a clip before you share it.

### Webcam layer

The webcam layer is **off by default**. If you turn on **Record my webcam with my clips** in **Settings → Recording** and choose a camera, MimiClip records that camera, without sound, whenever the replay buffer is running. The camera’s light stays on while it records. MimiClip never records the camera at any other time.

- **While it records**, MimiClip keeps only the most recent camera video, a little longer than your replay, or everything since a session recording or its current file started, in the `webcam` folder in its cache folder, and keeps overwriting it. That folder is deleted about 20 seconds after the replay buffer stops, and when MimiClip closes.
- **When you save a clip**, the matching part of the camera video is saved next to it, in a file with the same name ending in `.webcam`. Renaming or deleting the clip in MimiClip does the same to its webcam file.
- **When you share or post a clip**, the webcam is only in it if it’s shown on that clip. You can hide it or move it in the editor.

### Button overlay

The button overlay is **off by default**. If you turn on **Save the buttons I press with my clips** in **Settings → Recording**, your clips can show what you pressed.

- **Only the keys you pick.** On Windows, MimiClip checks the keys and mouse buttons you chose in the settings, plus Enter, Escape and your chat keys so it knows when you’re typing. It never looks at any other key. On Linux it only reads controllers.
- **Only in a game.** Keys are only checked while the replay buffer runs and the game is the window in front. On Linux, controller buttons are saved while a game is running.
- **Not in chat.** After you press a key that opens chat, nothing is kept until you press Enter or Escape, or stop typing for a while. You choose which keys open chat and how long that is.
- **It can’t see what a game asks for.** MimiClip can’t tell when a game’s own sign-in screen wants a password, so turn the overlay off before you type one inside a game.
- **Where it’s kept.** The most recent presses are held in memory, or all of them since a session recording or its current file started. When you save a clip, the ones from that moment are saved next to it, in a file with the same name ending in `.buttons`. Renaming or deleting the clip in MimiClip does the same to that file. They’re only in a clip you share if they’re shown on it.

### Automatic clips

Automatic clips are **off by default**. If you turn them on in **Settings → Automatic clips** and pick a game, MimiClip saves a clip or adds a marker when something happens in it, like a goal or an ace. It only uses what Counter-Strike 2, Dota 2 and Rocket League officially share with apps on your own computer.

- **It stays on your computer.** The game tells MimiClip over a connection that other devices can’t reach. Nothing about your matches is sent over the internet. An automatic clip is only posted to Discord, or announced to your Clip Together friends, if you turn that on too.
- **What it reads:** things like kills, deaths, goals, round and match results, and which player is you. In Rocket League this includes the names of the players in your match, which are only used to tell what you and your team did. None of it is kept. Only the clip or marker is, along with the clip’s title, such as “Ace”.
- **What it changes in your games.** For Counter-Strike 2 and Dota 2 it adds one small settings file to the game’s folder, with MimiClip’s address on your computer and a random code, which stops websites and other devices sending it made-up events. For Rocket League it turns on the game’s own stats setting. Turning the game off in MimiClip, or using **Settings → Uninstall**, undoes this.
- **Your Rocket League name** is only stored, in your settings file, if you type it in.

### Where your data is stored

Everything MimiClip creates stays on your computer, apart from what you share with the optional account described below:

| What | Linux | Windows |
| --- | --- | --- |
| Clips, recordings, screenshots and exports, and the webcam and button files saved with clips | `~/Videos/MimiClip/` | **Videos → MimiClip** |
| Settings, including any Discord webhook links and beta key you add, the last few copies from before an update, and your sign-in if you use an account | `~/.config/mimiclip/` | `%APPDATA%\mimiclip` |
| Library details, such as favourites and markers, and pictures you add to clips | `~/.local/share/mimiclip/` | `%APPDATA%\mimiclip` |
| Thumbnails, cache, the replay and webcam buffers, community pictures you’ve looked at, and short-lived copies made for your phone, Discord, a post or a message | `~/.cache/mimiclip/` | `%LOCALAPPDATA%\mimiclip` |
| Logs | `~/.cache/mimiclip/logs/` | `%LOCALAPPDATA%\mimiclip\logs` |

I can’t see, access or recover any of it. To delete your data, use **Settings → Uninstall**, which removes MimiClip and its folders and can also delete your clips, or delete these folders yourself. Uninstalling with Setup’s own uninstaller leaves your clips and settings in place, and anything automatic clips added to your games, so turn those off first.

### Logs

MimiClip keeps a log of what the app does, so problems can be tracked down. It’s written to `current.log` in the logs folder above. On each launch, and whenever it reaches 1 MB, the old log becomes `previous.log` and the one before that is deleted.

- **What’s in it:** times, settings, capture resolution, encoder checks, audio routing, when automatic clips and markers are made, whether Clip Together is connected and how many friends a clip reached, whether saves, exports, imports, updates and Discord posts worked, error types and, while recording, buffer size and how much of your CPU and graphics card MimiClip uses. Encoder names can show your GPU brand.
- **What’s left out:** captured video and audio, webcam video, game titles, clip names and paths, window titles, network addresses, Discord webhook links, account and group names, button presses and raw FFmpeg commands. Any message that looks like a file path, email address or token is replaced with “[private detail omitted]”.
- **Exporting:** **Export log** in the log terminal saves a copy wherever you choose. On Windows you can tick **Include system specs for this export** to add your Windows version, CPU, RAM, graphics cards, driver versions and display modes to that one file. It never includes your account name, computer name, serial numbers or network address, and the box is unticked again next time.

MimiClip never uploads a log. If you share one, for example in a GitHub issue, read it first.

### Update checks

Update checks are **off by default**. If you turn on **Check for updates when MimiClip starts** in **Settings → Updates**, MimiClip checks at most once a day. It also checks when you click **Check for updates**. MimiClip never downloads or installs an update unless you click **Download and install**.

A check asks GitHub’s public API for the list of MimiClip releases. GitHub receives your IP address and a label saying the request comes from a MimiClip update check. No clips, settings, usage information or identifiers are sent. MimiClip only remembers when it last checked, in your settings file.

If you click **Download and install**, MimiClip downloads the new version's files from the release on GitHub: the Windows installer or portable ZIP, or on Linux the Linux download or, if there isn't one, the release's source code. GitHub receives your IP address and a label saying the request comes from the MimiClip updater. MimiClip checks each file against the release's published checksums before installing it, keeps the download in its cache folder only until it's installed, and sends nothing about you or your clips. It also notes the new version number there until it opens again, so it can tell you whether the update worked.

### Private betas

Some early versions are private. If you were given a beta key, you can enter it at mimiclip.cc/beta or in **Settings → Updates**. MimiClip then keeps it in your settings file and sends it to mimiclip.cc when it checks for updates and when you download a beta. Press **Remove** to stop that.

- **What the server gets:** the key and your IP address, as with any website. It only remembers the address for a few minutes, in memory, to stop people guessing keys.
- **What it keeps:** a scrambled copy of the key with its last four characters, when I made it, who I made it for, how often it downloaded the newest beta, and whether it was used to make an account, but not which one. It keeps nothing about your computer. Ask me, and I’ll delete all of it.

### Discord status

This is **on by default**. When the Discord app is running on your computer, MimiClip asks it to show “Playing MimiClip” in your status. The status says whether you’re browsing clips, clipping or editing a clip. While the replay buffer runs, it names what MimiClip is clipping: the game it detects, such as “Clipping VALORANT”, or “Clipping Desktop” when it doesn’t detect one. The status also shows how long MimiClip has been open, and has buttons to the MimiClip website and GitHub.

MimiClip sends this only to the Discord app on your own computer, not over the internet itself. Discord then shows it to people who can see your status, under Discord’s [privacy policy](https://discord.com/privacy). Apart from the name of the game you’re clipping, MimiClip doesn’t tell Discord anything about your clips, your games or anything else.

To stop it, turn off **Show “Playing MimiClip” in my Discord status** in **Settings → General**. The status disappears straight away, and also whenever you quit MimiClip.

### Sharing clips

**Make a Discord copy**, copying and drag and drop all create files on your computer. Once you send a clip to Discord, a browser or anywhere else yourself, that service’s privacy policy covers it.

If **Mic noise removal** is on, MimiClip cleans up the mic track on your computer while it makes a copy. Nothing is sent anywhere for it.

### Send to phone

**Send to phone** shows a QR code for a link on your own network. Your phone loads the clip straight from your computer over Wi-Fi or a cable, so nothing goes through the internet or any other company.

- **One clip, for a short time.** The link only works for the clip you chose, contains a long random code that can’t be guessed, and stops working when you close the window or after 15 minutes. You can change the time in **Settings → Sharing**.
- **Anyone on the same network who has the link** can watch and download the clip while it works, so only use it on networks you trust.
- **Phone-friendly copies.** If a phone can’t play the clip as it is, MimiClip makes a copy in its cache folder and deletes it when the window closes.
- **Finding the address.** MimiClip asks your computer which network address it uses, to put it in the link. This sends nothing.
- **On Windows**, Windows Firewall may ask whether MimiClip can use your network the first time. Your phone can only connect if you allow it.

To hide it, turn off **Offer “Send to phone” on clips** in **Settings → Sharing**.

### Post to Discord

Posting to Discord sends a clip over the internet, and only to channels you add yourself.

- **Adding a channel.** You paste a webhook link that you create in Discord, under **Server Settings → Integrations → Webhooks**. MimiClip only accepts links to Discord, and asks Discord about the link once to show which channel it posts to.
- **What a post sends.** The video, the message you set, which is the clip’s title unless you change it and can also include the game, date and length, and the name to post under if you set one. Posts never ping anyone. If the clip is too big for the channel, or in a format some people can’t play, MimiClip first makes a suitable copy in its cache folder, and deletes it after posting.
- **Automatic posting** is off for every channel. If you turn on **Post every new clip here automatically**, each new clip you save is posted to that channel without asking.
- **Who sees it.** Discord receives your IP address and a label saying the request comes from MimiClip. It shows the post to everyone who can see that channel, under Discord’s [privacy policy](https://discord.com/privacy). To remove a post, delete it in Discord.
- **The webhook link** is stored in your settings file. Anyone who has it can post in that channel, so don’t share your settings file. MimiClip never writes the link to its logs. To remove it, delete the channel in **Settings → Sharing**, and delete the webhook in Discord if you no longer need it.

### Sharing your setup

**Settings → Sharing → Your setup** saves your theme, shortcuts and other choices to a file you can give to friends. You pick which parts go in. It never contains your Discord links, account, folders, devices, pictures or game files. MimiClip doesn’t send the file anywhere, unless you post your setup in the community yourself.

When you open someone else’s setup, MimiClip shows every change first. A setup can’t turn on your webcam, the button overlay, posting, clip clean-up or automatic clips.

### Optional account

MimiClip does everything except the **Community** page and Clip Together without an account. If you don’t make one, the only thing the server gets, apart from a beta key if you entered one, is the question whether new accounts are open, when you open the **Community** page or **Settings → Account**. It says nothing about you, but the server sees your IP address, as with any website. You can hide all of it by turning off **Use the community and Clip Together** in **Settings → Account**.

- **Making one** takes a username, a password, and the month and year you were born. You have to be at least 13. The server only keeps the month you turn 18, so it can start under-18s with a more private profile.
- **Your password never leaves your computer.** The app turns it into a scrambled key and sends that. The server scrambles it again before storing it, so I can’t read your password.
- **Your user ID** is a number the server gives you. You can pick your own instead. Anyone can use your ID to find you.
- **Two-step sign-in** is optional and works with any authenticator app. Its key is stored encrypted, and recovery codes are stored scrambled.
- **An email address** is optional. It’s stored encrypted, and only used to reset a forgotten password and to warn you about security changes. There are no newsletters. Emails go through a mail service, which I’ll name here before email is switched on.
- **What else the server keeps:** when you made the account, whether you’re signed in on Windows or Linux and when that sign-in was last used, your friends, friend requests and blocks, the nicknames and notes you write about people, your Clip Together groups with their names, members and join codes, and the choices you make about who can reach you. A sign-in is deleted after 90 days without use.
- **Your IP address** reaches the server, as with any website. The server only remembers it for up to a day, in memory, to stop people guessing passwords or making lots of accounts. It keeps no request logs. If a request fails because something is broken, the web server may note its address with the error.
- **Where it runs.** On a server I rent from Webdock in Denmark, at mimiclip.cc, under its [privacy policy](https://webdock.io/en/docs/legal/privacy-policy). It makes an encrypted backup every night and keeps the last 14, so things you delete are gone from the backups about two weeks later. Pictures and clips aren’t in the backups.
- **On your computer**, your sign-in is saved in your settings folder. Windows locks it to your Windows account, and on Linux only your user can read it. Pictures and clips you’ve looked at in the community are kept in the cache folder, up to a size you choose in **Settings → Account**.
- **Getting a copy.** **Settings → Account → Your data** saves everything the server has about you to a file.
- **Deleting it.** **Settings → Account → Delete account** removes your account, profile, posts, pictures, clips, friends and sign-ins from the server straight away, and your chats for both people. What you sent in group chats goes too. A group you own passes to another member, or is deleted if you were the last one. An ID you picked stays reserved, so nobody else can pretend to be you, but nothing links it to you any more. What reports say, and orders you paid for, are kept as described below.
- **Other servers.** You can enter the address of an account server someone else runs. Then they receive all of this instead of me, so only use one you trust.

### Your profile

Your display name starts as your username. Everything else on your profile is optional. The server keeps the details you add, including pronouns, text about you, pictures, colours, status, games and links to your other accounts.

When you’re signed in, MimiClip can load your profile for the sidebar as soon as it connects for live updates. Your name and picture may be visible when you share your screen. To hide them in the sidebar, turn off **Show my name and profile picture in the sidebar** in **Settings → Account → Looks**. This only changes the sidebar on this device.

- **Who sees it.** Your ID, name, picture and colours can be seen by anyone with an account. You choose whether the rest is for everyone or only your friends, and each link can be for friends only. Under-18s start with friends only, and can’t be found by name until they turn that on.
- **Top 5 most played games.** To suggest games, MimiClip reads how long Steam says you’ve played your installed games, and which games your clips are from. It only does this on your computer, when you click **Add a game**. Only the games you add are sent, with the hours, words and picture shown next to them.
- **Badges.** Some badges, such as pride flags, can say something personal about you, like who you love, your gender or where you’re from. You only have them if you pick them yourself, and only your friends see them unless you choose everyone. MimiClip shows them and uses them for nothing else. When you take one off, it’s removed from the server.
- **Local time.** Your local time is only shown if you turn it on, for your friends or for everyone. MimiClip then sends how many minutes you’re ahead of or behind UTC, worked out from your computer’s clock, and never where you are. Turning it off removes it from the server.
- **Being online.** While you’re connected, friends can see that you’re online. You can appear invisible, or turn this off for good.

### Posts and messages

Nothing is ever posted by itself. A clip, screenshot, setup or config only goes to the server when you press **Post** or send it in a message. A picture you paste or a file you drop into a chat stays on your computer until you send the message, and its file name isn’t sent.

- **What a post sends:** the file, a small preview picture, the title, the description and the game’s name if you leave it in. You choose who can see it: everyone, your friends, anyone with its code, or only you.
- **Hidden details are removed.** Photos and videos can say where they were taken. The server strips details like that before anyone else can load them.
- **Messages** are stored encrypted on the server, but they aren’t end-to-end encrypted. The server has the key, so I could technically read them. I only look at messages that someone reported. Deleting a message removes it for everyone in the chat.
- **Group chats.** Everyone in a group can read what’s written there and see who’s in it, also people you aren’t friends with. New people only see messages from when they joined, unless the group’s owner lets them read older ones. The owner can delete messages and remove people. When you leave, what you wrote stays, unless you choose to delete it too. Only friends can invite you, and you can turn that off or let them add you without asking. The server keeps the group’s name, picture, members and open invites. The name is stored encrypted, like messages.
- **Read receipts** tell a friend that you’ve seen their message. You can turn them off.
- **Links** in messages and profiles are never opened or previewed by themselves. MimiClip asks first and shows where a link goes.
- **Reports.** When you report a person, a post or a message, I get an encrypted copy of it. For a message, that includes up to five messages before it. The person isn’t told who reported them. The copy is deleted a year after the report is closed.
- **Breaking the rules** can get a post removed or an account suspended. MimiClip tells you why, and you can answer in the app. I may have to give information to the police or a court when the law requires it.

### Paying for a user ID

Your first custom ID is free, and you get another free change every 4 months. Changing it more often costs money, and that’s the only thing in MimiClip that does.

- **Stripe takes the payment** on its own page, in your browser, under its [privacy policy](https://stripe.com/privacy). Your card details go to Stripe and never reach MimiClip or me.
- **The server keeps** which ID you bought, when, the price, and whether it was paid or refunded. I have to keep records of sales for tax, so paid orders stay after you delete your account, without your account attached.

### Clip Together

Clip Together needs an account, and stays **off until you make or join a group**. When you save a clip, MimiClip tells the server, which tells the friends in your groups who have it on, and their MimiClip saves a clip of their own.

- **What’s sent:** your username, your groups and how many seconds the clip is. Never video, sound, what you’re playing or a clip’s name. The server passes it on and doesn’t store it.
- **While it’s on**, MimiClip stays connected to the server, and the others in your groups can see that you’re there.
- **Clips a friend starts** are saved on your computer like any other, and nobody else gets them. You can mute people, switch off single groups, only allow it while you’re in a game, turn off either direction, or turn all of it off in **Settings → Clip Together**.

### Importing clips from other apps

**Settings → Import** brings in clips from other clipping apps on your computer, such as Medal, SteelSeries Moments, NVIDIA, AMD and OBS Studio. To find them, MimiClip looks in the folders those apps save to by default, reads the recording folder from OBS Studio’s profile settings, and looks in any folder you add. Importing copies clips into your MimiClip folder and leaves the originals where they are, unless you choose to move them, or to put the old ones in the trash once every copy has been compared with its original.

**Tell me in the library when clips from other apps are found** is on by default. It makes MimiClip look in those folders when it starts, and only tells you what it found. All of this happens on your computer, and nothing is sent anywhere.

## Children

MimiClip isn’t aimed at children and doesn’t knowingly collect information from them. You have to be at least 13 to make an account. Under 18, only friends can message you, invite you to a group chat, or see your local time and the badges you pick. Adults and under-18s can only join the same group chat if they’re friends. Under 18, your profile also starts out for friends only.

## Changes to this policy

If MimiClip or the website starts handling data differently, I’ll update this policy and the date at the top. You can see every past version in this file’s history.

## Contact

For privacy questions, email [enquires@mimiclip.cc](mailto:enquires@mimiclip.cc). Cloudflare forwards it to my own inbox, and I only use what you send to answer you. For bugs, [open an issue on GitHub](https://github.com/Mimiasfff/Mimi-Clips/issues/new/choose). Issues are public, so don’t include personal information, clips or logs that show private details.
