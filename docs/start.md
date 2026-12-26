# Start Roost on a Raspberry Pi

Roost shows a live map and a list of what is around you. It only displays: it sends nothing. These steps end with a made-up demo on your screen that you have changed yourself. If your Pi already runs, start at step 2; the rest should take about five minutes.

Roost is early and not fit for operational use.

## What you need

- A Raspberry Pi 3, 4, 5 or Zero 2 W, its power supply, and a microSD card of 32 GB or more.
- A screen, keyboard and mouse for the Pi. Without them, use [another computer's screen](#use-another-computers-screen).
- Internet for the setup. Roost does not use it after that.

## 1. Set up the Pi

Skip this if the Pi already starts to a desktop. If it came as a kit, put it together first, with its fan or heatsink.

**If the card came with Raspberry Pi OS on it**, as some kits' cards do, there is nothing to write. Go to "Start it".

**If the card is blank**, on another computer:

1. Install [Raspberry Pi Imager](https://www.raspberrypi.com/software/) and put the card in. Some kits include a USB card reader for this.
2. Choose your Pi, then **Raspberry Pi OS (64-bit)**, then the card.
3. Under Customisation, set a username, a password and your Wi-Fi.
4. Press **Write**. This erases the card.

**Start it:**

1. Put the card in the Pi. Plug in the screen, keyboard and mouse, then the power. On a Pi with two screen sockets, use the one marked `HDMI0`. The first start takes a few minutes.
2. If it asks for your country, a username and password, and Wi-Fi, answer. If it offers a browser, pick either. If it offers to update the software, that can take half an hour, and Roost does not need it.
3. **While you still have internet, open the web browser once.** New versions of Raspberry Pi OS come without one, and offer you Chromium or Firefox to download. Either works.

## 2. Get Roost

Open the Terminal on the Pi and type:

```sh
uname -m
```

It must say `aarch64`. If it says anything else, go back to step 1 and write the card with the 64-bit system.

Then paste these three lines (Ctrl+Shift+V in the Terminal):

```sh
curl -LO https://github.com/kuma-djt/Roost/releases/download/v0.1.0/roost-0.1.0-linux-arm64.tar.gz
tar -xzf roost-0.1.0-linux-arm64.tar.gz
cd roost-0.1.0-linux-arm64
```

There is nothing to install. If the Pi has no internet, download that file on another computer, carry it over on a USB stick, and start at the `tar` line in the folder you copied it to.

## 3. Start the demo

```sh
./roost --registry examples/registry.fictional.json examples/demo.jsonl
```

It answers `Open http://127.0.0.1:7878 in a browser on this machine.` Leave the Terminal open, and open that address in the Pi's browser.

![A sentence with coloured words, beside a map with ten tracks](look/start-sentence.png)

Press **Show my view**.

![The map and the list, side by side](look/start-view.png)

These are made-up aircraft, boats and drones in the middle of the Atlantic, so there is only sea, and the page says "No detailed map here".

## 4. Make it yours

Press **Change this view**. Each coloured word in the sentence is a choice: tap one, pick an answer, and the map beside it changes at once.

Try it: tap **everything**, pick **Boats**, and press **Show my view**. Only the four boats are left.

Tap a row in the list to find it on the map. **Night** makes the screen dark.

Roost remembers your choices in a file called `roost.json`, in its own folder. Copy that file into Roost's folder on another Pi and it opens with the same view.

## 5. Stop and start again

To stop, press Ctrl+C in the Terminal. To start again, open a Terminal and type:

```sh
cd ~/roost-0.1.0-linux-arm64
./roost --registry examples/registry.fictional.json examples/demo.jsonl
```

The demo lasts three minutes. After that the tracks grow old and fade, as real ones do when nothing more is heard. Start it again to replay it.

## What next

- **Streets for your area.** Someone with internet makes one file and you copy it into the `maps` folder: [maps.md](maps.md).
- **Real feeds.** Roost shows what Pidgin, a separate program, hears from your receivers. It needs Pidgin v0.3.0 or newer: see [Live feeds](../README.md#live-feeds).

## If something is wrong

| What you see | What to do |
|---|---|
| `cannot execute binary file` | The file is for another kind of computer. Download the one ending in `linux-arm64`. |
| `No such file or directory` | You are not in Roost's folder. Type `cd ~/roost-0.1.0-linux-arm64`, or the place you unpacked it. |
| `cannot use port 7878` | Roost is already running in another Terminal. Use that one, or stop it with Ctrl+C. |
| The browser cannot connect | Roost is not running. Look at its Terminal, and start it again. |
| "Roost has stopped answering" | The same: start it again. The page comes back by itself. |
| The shapes have gone hollow | Nothing more is being heard, because the demo has ended. Start it again. |
| The map or list is empty | Your choices leave everything out. Press **Change this view** and pick **Everything**, **Any distance** and **The middle of the tracks**. |

## Use another computer's screen

Roost answers only the Pi it runs on. To see it from a Windows, Mac or Linux computer on the same network, write the card with Imager as in step 1, and under Customisation also set a hostname and turn on SSH. Do this even if the card came with a system on it, because that one waits for a screen. Put the card in the Pi, plug in the power, and give it a few minutes. Then type this on that computer, in PowerShell or a terminal, with your own username and hostname:

```sh
ssh -L 7878:127.0.0.1:7878 <username>@<hostname>.local
```

You are now typing on the Pi. Do steps 2 and 3 there, and open `http://127.0.0.1:7878` in your own computer's browser. It works while that window stays open. The Pi needs no screen or browser of its own, and nobody else on the network can open the page.
