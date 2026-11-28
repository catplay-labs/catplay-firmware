# Manual certificate provisioning

Use this procedure to install the local MFi certificate and identity in
`/persist` before using a dongle that requires manual certificate provisioning
in a car.

## Download the files

While your computer still has Internet access, download both files:

```sh
curl --fail --location --output certificate.p7b 'https://github.com/catplay-labs/catplay-certs/raw/refs/heads/main/mfi/certificate.p7b'
curl --fail --location --output identity.pk8 'https://github.com/catplay-labs/catplay-certs/raw/refs/heads/main/mfi/identity.pk8'
```

Keep the filenames `certificate.p7b` and `identity.pk8` unchanged.

## Connect to the dongle and copy the files

Before copying, connect your computer to the dongle's CatPlay Wi-Fi AP:

- Network: `C2A_AP`
- Default password: `lovec@ts`
- Dongle SSH address: `root@192.168.50.2`

From the directory containing the two downloaded files, run:

```sh
scp -O certificate.p7b identity.pk8 root@192.168.50.2:/persist/
```

`-O` uses the SCP protocol for compatibility with the dongle's SSH server.
The files must be placed directly in `/persist`, without an extra subdirectory.

Save the files to flash and reboot the dongle to load them:

```sh
ssh root@192.168.50.2 'sync && reboot'
```

Preserve `/persist` during future wizard updates with `--keep-persist`.
If an update replaces `/persist`, repeat this procedure before using the
dongle in a car.
