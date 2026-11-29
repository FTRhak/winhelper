# winhelper

A tiny native Windows 10/11 strip showing CPU / RAM / GPU load, internet status
and download / upload speed. Hover it for the details: RAM used / total, public
IP, LAN IP and the approximate location of the public IP.

## Privacy

To show the public IP and its location, WinHelper sends one HTTPS request to a
third-party service when it starts, when Windows reports internet access again
after being offline, and whenever you choose **Refresh IP now**.
That service sees your public IP address. It tries these in order and stops at
the first one that answers:

1. [ipwho.is](https://ipwho.is/)
2. [ipinfo.io](https://ipinfo.io/)
3. [ipify](https://www.ipify.org/) (IP only, no location)

Nothing else is sent; the request carries only the generic user agent
`WinHelper/0.1`. The LAN IP, internet status and transfer speeds are read
locally and never leave the machine.
A setting to turn the lookup off is planned (milestone M4).

## Files an app reads and writes

In the detail tooltip, rest on **Disk**, then on an app: a panel lists the files
that app reads and writes the most. Windows keeps no per-file counters, so
WinHelper traces file I/O with a kernel event trace (ETW) while that panel is
open, and stops when it closes. Starting such a trace needs administrator
rights (or membership in the *Performance Log Users* group), so the panel says
"Needs administrator rights" unless WinHelper runs as administrator. File paths
stay on the machine: they are never stored, logged or sent anywhere.
