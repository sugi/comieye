# Reading in a web browser

`comieye serve` shows the same library and reader in a web browser, for example on a phone or tablet.
It ends by itself when nobody has used it for 30 minutes.

The examples start `comieye`. If you built it yourself and did not install it, type `./run.sh` instead.

## First start

1. Set a password. It needs 8 characters or more.

   ```sh
   comieye password
   ```

   The command asks for the password. comieye stores only a hash of it, never the password itself.

2. Let other devices connect. In the desktop window, open "Settings" and set "Address and port" to `0.0.0.0:8424`.
   Or add this to `~/.config/comieye/settings.toml`, on Windows to `%APPDATA%\comieye\settings.toml`:

   ```toml
   [web]
   address = "0.0.0.0:8424"
   ```

3. Start it.

   ```sh
   comieye serve
   ```

4. Type the address that it prints into the browser of the phone, for example `http://192.168.1.20:8424/`.
   Or scan the QR code below the address with the camera of the phone. The code holds only the address, not the password.
   It is shown only in a terminal, and only when other devices can connect.

Without step 2, only this computer can connect. Then a password is optional, and without one every user of this
computer can open comieye.

## Settings

All of them are optional. These are the default values:

```toml
[web]
address = "127.0.0.1:8424"
idle_exit_minutes = 30   # from 1 to 1440
hosts = []               # names besides IP addresses and localhost, such as "comics.example.org"

[library]
allow_delete_from_web = false
```

`comieye serve --address 0.0.0.0:8424` uses another address once.

## On the phone

- Tap the left or right side of the screen to turn the page, or swipe. Both follow the reading direction of the book.
  In a right-to-left book, the left side goes on to the next page.
- Tap the middle to show or hide the toolbar.
- When a page is larger than the screen, move it with one finger. A tap at the side shows the next part of the page first.
- On a slow network, pages come with fewer pixels while you turn quickly. The page you stop at becomes sharp a moment later.

A browser stays logged in for 90 days after its last use, also when comieye has ended in the meantime.
"Log out" in the library ends the login of that browser. Setting a new password ends all logins.

After 5 wrong passwords, a device has to wait before each further try, at most one minute.

## Firewall

If the phone cannot connect, a firewall on this computer probably blocks the port. Allow TCP port 8424 for your home
network only. For example, with `ufw` and a network that starts with 192.168.1:

```sh
sudo ufw allow from 192.168.1.0/24 to any port 8424 proto tcp
```

**Do not open this port to the internet.** The traffic is plain HTTP, so others on the way could read the password.
From outside your home, use a VPN, or HTTPS as described below.

## HTTPS through a proxy

Run a web server with a certificate on the same computer, and let it pass requests on to comieye.

1. Leave `address` at `127.0.0.1:8424`, so that nobody can go around the proxy.
2. Add the name to the settings: `hosts = ["comics.example.org"]`. comieye refuses names it does not know.
3. Set a password. comieye does not start without one when `hosts` has a name.
4. Set up the proxy. It must pass on the `Host` header.

Caddy does everything needed by itself:

```text
comics.example.org {
    reverse_proxy 127.0.0.1:8424
}
```

nginx needs these lines in its `server` block:

```nginx
location / {
    proxy_pass http://127.0.0.1:8424;
    proxy_set_header Host $http_host;
    proxy_set_header X-Forwarded-For $proxy_add_x_forwarded_for;
    proxy_buffering off;
}
```

`X-Forwarded-For` lets comieye count wrong passwords for each device. Without it, somebody who guesses passwords
also makes you wait. comieye believes this header only when the proxy runs on the same computer.

## Starting on demand with systemd

systemd can keep the port open and start comieye when a browser connects. Then nothing runs while nobody reads.

1. Set the password as described above.
2. Copy both files from [contrib/systemd](../contrib/systemd) to `~/.config/systemd/user/`.
3. In `comieye.service`, write the path of your `comieye` program. In `comieye.socket`, set the address to
   `0.0.0.0:8424` if other devices should connect.
   With systemd, this address is used, and `address` in the settings file is not.
4. Run these commands:

   ```sh
   systemctl --user daemon-reload
   systemctl --user enable --now comieye.socket
   ```

This works while you are logged in to the computer. To make it work without that, run `loginctl enable-linger`.

If it does not work, `systemctl --user status comieye.service` shows the reason. After a failed start, repair the cause and
run `systemctl --user restart comieye.socket`.

## Messages

| Message | What to do |
|---|---|
| Other devices can reach comieye. That needs a password | Run `comieye password` |
| comieye does not know this name | Use the IP address, or add the name to `hosts` |
| The request came from another website, or a proxy has changed its Host header | Let the proxy pass on the `Host` header, with its port |
| comieye does not answer | It has ended because nobody used it. Start it again |
