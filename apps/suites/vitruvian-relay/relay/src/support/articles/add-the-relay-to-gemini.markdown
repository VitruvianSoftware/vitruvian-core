---
id: add-the-relay-to-gemini
title: Add the relay to Gemini
summary: Add the relay to Gemini as a custom connector with one address, and mention it with the @ chip. Custom connectors are only on personal Google accounts.
tags: gemini, connector, custom connector, add, setup, url, address, chip, @, personal account, google
---
Gemini signs in through the relay's own sign-in, so it needs only one address. You do not need a client ID or secret.

## Before you start

- Custom connectors in Gemini are only available on personal Google accounts. A work account does not have the Custom option.
- Gemini only uses a connector when you ask for it. In a chat, type `@` and pick the connector with the @ chip. Without the chip, Gemini does not call it.

## Steps

1. Open the dashboard at https://relay.vitruviansoftware.dev, sign in, and choose the computer. Its page lists the Gemini steps and the address for Gemini.
2. In Gemini, add a custom connector (an MCP server).
3. For the server URL, paste the address for Gemini. It looks like `https://relay.vitruviansoftware.dev/mcp/app/<device id>`.
4. Leave the client ID and secret blank.
5. Sign in with the same account you used on the dashboard, and choose **Allow**.
6. In a chat, type `@` and pick the connector, then ask for what you want done.

## Good to know

- One Allow gives that Gemini account access to every computer on your account. To cut access off, remove the computer in the dashboard.
- If the dashboard shows only one address, with a client ID and secret to ask the person who invited you for, Gemini sign-in is not switched on for this relay yet.
- If Gemini does not list the tools, check that the connector is mentioned with the @ chip, and that the computer is online ("A computer shows as offline").
