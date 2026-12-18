---
layout: page
title: Privacy
permalink: /privacy/
# DRAFT: not built until the owner approves the text and removes this line.
# Before publishing (see the PR description for the full list):
#   - create the privacy@vitruviansoftware.dev mailbox or group, so mail to it
#     reaches someone (a group must let anyone on the web post: groups made
#     through the Cloud Identity API only accept mail from inside the org);
#   - statistics and recordings have no automatic deletion yet, and the page
#     says so; once a scheduled purge exists, state its period instead;
#   - have a lawyer review it, including whether session recordings need consent
#     where EU or UK visitors are concerned.
published: false
eyebrow: Privacy
heading: What we collect, and why.
lead: >-
  We collect as little as we can. This page says what that is, for this website
  and for Vitruvian Desktop Relay, including its waitlist.
description: >-
  Privacy policy for vitruviansoftware.dev and Vitruvian Desktop Relay: what
  Vitruvian Software collects, who else sees it, how long it is kept, and how to
  have it deleted.
---

<section class="section">
<div class="container article-body" markdown="1">

**Last updated:** DRAFT, not yet in effect.

This policy is from Vitruvian Software, LLC ("we"). It covers this website,
vitruviansoftware.dev, and Vitruvian Desktop Relay: the relay service at
relay.vitruviansoftware.dev, its sign-in at auth.ipv1337.dev, and its waitlist.

## The short version

- We don't sell your information, and we don't use it for advertising.
- This website sets no cookies.
- Vitruvian Desktop Relay passes your AI app's requests to your own computer.
  It does not keep what those requests contain.
- Our network provider, Cloudflare, carries relay and sign-in traffic and can see
  it in transit. Details below.
- You can ask us to delete what we hold about you, with the limits explained
  below.

## This website

**Hosting.** The site is hosted on GitHub Pages. GitHub receives your IP address
and browser details when it serves a page, under
[GitHub's privacy statement](https://docs.github.com/en/site-policy/privacy-policies/github-general-privacy-statement).

**Fonts.** Pages load their fonts from Google Fonts, so Google receives your IP
address and browser details, under
[Google's privacy policy](https://policies.google.com/privacy).

**Visit statistics.** Two services count visits: Cloudflare Web Analytics, and
Umami, which we run ourselves at stats.vitruviansoftware.dev. They record which
pages are read, which site sent you, your browser and device type, your
approximate location, and how fast pages load. Umami also counts clicks on
download, project, donate, and article-feedback buttons, plus basic article
reading-time and scroll-depth milestones. Neither uses cookies, and Umami doesn't
store your IP address. Cloudflare keeps its raw data for 7 days, then only
totals.

**Session recordings and heatmaps.** Umami also records how visitors use each
page: what is shown, clicks, scrolling, mouse movement and moves between pages,
for up to 5 minutes per visit. We use this to see where pages confuse people.
Whatever you type into a form field is masked before it leaves your browser, so
we never see it. Recordings are stored only on our own Umami server.

Umami can't tell us who a visitor is, so we can't look up or delete one person's
statistics or recordings. We don't delete them on a schedule yet, so they stay
until we delete them ourselves.

**Error reports.** If a page hits an error, your browser sends a report to our
own error tracker (Sentry, which we run ourselves): the page, your browser and
what went wrong. The reporting script itself loads from Sentry's network.

**Your settings.** Your choice of light or dark theme, and any article
helpfulness toggle choice you click, are saved in your own browser so they stay
selected on revisit. Theme choices are never sent to us.

**Donations.** Donations are handled by Stripe. Stripe collects your payment
details; we never see your card number. Stripe shares with us the amount, the
date and the details you give it, such as your name and email address. We also
pass Stripe a note of where you came from (the page or site that sent you to the
donate page), so we know which projects people support.

## Vitruvian Desktop Relay

**Your account.** You sign in through our sign-in service, Zitadel, which we run
ourselves at auth.ipv1337.dev. It holds your name, email address and password
(stored only as a hash), and for security it records details of each sign-in,
such as your browser and IP address. Anyone can create an account there; having
one doesn't put you on the waitlist.

**Your computers.** For each computer you connect, the relay keeps the name you
gave it, its public key, your account id, when it was added and when it was last
online. If you remove a computer, it is marked removed and stops working; the
record of it stays.

**Activity.** For each request an AI app sends to your computer, the relay
records your account id, which computer, which AI app, the tool's name, the
time, how long it took, its size and whether it worked. Activity records are
deleted after 30 days.

**What it doesn't keep.** The relay never writes down what was in a request or
its answer. They exist only in the relay's memory while the request is handled,
and after it finishes for at most 5 minutes if your AI app comes back for a
result that took a long time, or at most 30 minutes if a tool panel asks the
relay to keep that result. The relay's operational logs hold the same kind of
details as the activity records, never request contents.

**Help tools.** When an AI app uses the relay's help tools, the relay records which help articles it returned or read and how the problem ended, never the search words or notes.

**Cookies.** The relay's pages use cookies only to keep you signed in and to
protect sign-in: they are not used for tracking.

**On your own computer.** The vrelay app keeps a full log of each request,
including its contents, on your computer only. We can't see it. You can delete it
at any time.

**Your AI app.** The AI app you connect, such as Claude or Gemini, sees what it
asks your computer to do and what comes back. Its own privacy policy covers that.

## The waitlist

If you join the waitlist, we keep your account id, the date you joined, the date
you last signed in to the waitlist or changed your answers, and your answers to
two optional questions: which AI app you use, and what you would use Vitruvian
Desktop Relay for. Please don't put personal details in that second answer.

We see your answers, and whether you have since connected a computer, on a page
only we can open. We use them to decide who to invite and when, and to
understand what people want. We may email you at your account's address about an
invitation. We don't send marketing email.

**Leaving.** The waitlist page has a **Remove me from the list** button, which
deletes your entry straight away. An entry nobody has touched for 12 months is
deleted automatically.

## Cloudflare

Cloudflare provides our DNS and visit statistics, and it is the network in front
of the relay, the sign-in service, the statistics server and the error tracker.
The encryption between your browser or computer and those services ends at
Cloudflare's network, which then passes the traffic on to our servers. So
Cloudflare can see that traffic as it passes through, including requests to your
computer and the password you type when signing in. Cloudflare handles it under
[Cloudflare's privacy policy](https://www.cloudflare.com/privacypolicy/).

## Who else sees it

- **GitHub:** hosting this website.
- **Google:** fonts on this website.
- **Cloudflare:** as described above.
- **Sentry:** the reporting script on this website loads from Sentry's network.
- **Stripe:** donations.
- **Your AI app:** what it asks your computer to do.

Everything else (relay data, sign-in data, statistics, recordings, error reports)
is stored on servers we run ourselves, in the United States.

We would disclose information if the law required it.

## How long we keep it

| What | How long |
|---|---|
| Relay activity records | 30 days |
| Waitlist entries | Until you remove yourself, or 12 months after your last visit |
| Statistics and session recordings | Until we delete them (no automatic deletion yet) |
| Your account and computers | Until you ask us to delete them |
| Backups of the relay, sign-in and statistics databases | 7 days |

## Your choices

You can ask us what we hold about you, ask us to correct it, or ask us to delete
your account, computers, activity and waitlist entry, by emailing
[privacy@vitruviansoftware.dev](mailto:privacy@vitruviansoftware.dev). We'll
answer within 30 days. Deleted data can stay in backups for up to 7 more days.
Our sign-in service keeps a security history of account changes that may still
show your account existed after it is deleted.

You can block the visit statistics, recordings and error reports with any
content blocker; the site works the same without them.

## Children

None of this is meant for children under 13, and we don't knowingly collect
information from them.

## Changes

If we change this policy, we'll update the date at the top of this page. If a
change affects how we use information we already hold, we'll say so here before
it takes effect.

## Contact

Vitruvian Software, LLC:
[privacy@vitruviansoftware.dev](mailto:privacy@vitruviansoftware.dev)

</div>
</section>
