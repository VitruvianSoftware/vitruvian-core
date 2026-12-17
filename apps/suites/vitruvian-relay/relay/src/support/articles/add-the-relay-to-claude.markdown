---
id: add-the-relay-to-claude
title: Add the relay to Claude
summary: Add your Mac's relay address to Claude as a custom connector, with the OAuth client ID from the dashboard.
tags: claude, connector, custom connector, add, setup, url, address, oauth, client id, mcp
---
Claude reaches your Mac through a custom connector. Each Mac has its own address, which the dashboard shows.

## Steps

1. Open the dashboard at https://relay.vitruviansoftware.dev, sign in, and choose the computer. Its page shows the address and the OAuth client ID to use.
2. In Claude, open **Settings**, then **Connectors**, then **Add custom connector**.
3. Give it any name, such as the name of your Mac.
4. For the server URL, paste the address from the dashboard. It looks like `https://relay.vitruviansoftware.dev/mcp/d/<device id>`.
5. Open **Advanced settings** and set the OAuth client ID to the one the dashboard shows. Leave the secret empty.
6. Choose **Add**, then **Connect**, and sign in with the same account you used on the dashboard.

## Good to know

- The address is the default computer for that connector. The AI app can still name another of your computers in a call. See "Using several computers from one conversation".
- If the Mac does not show up, or shows offline, see "A computer shows as offline".
- If you use the agent plugin, the `vrelay-setup` skill walks through these steps.
