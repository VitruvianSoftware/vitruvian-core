---
id: limits-and-rate-limits
title: "Limits: rate limits, call time and computers"
summary: Each person can make about 60 calls a minute, a call lasts at most 90 seconds, and each person can have 5 computers. There is no monthly quota.
tags: limits, limit, rate limit, rate limited, too many requests, quota, budget, 90 seconds, timeout, plans, billing, usage, 5 computers, error
---
## Calls per minute

Each person can make about 60 tool calls a minute, with a burst of 20 at once after a quiet spell. It counts per person, not per computer or per AI app, so a second AI app does not get a second allowance.

If you go over, the relay says: "Too many requests from your account; wait a minute and try again." Wait a little and try again. A runaway loop in an AI app is the usual cause.

The relay's own tools have separate allowances, so they do not use up your calls:

- `check_request` has its own allowance: 600 a minute, with a burst of 30.
- `list_devices` and `relay_help` share an allowance: 60 a minute, with a burst of 20.
- `get_tool_result`, `list_remote_tool_calls` and `keep_tool_result` count against `check_request`'s allowance, and `who_am_i` against the one `list_devices` and `relay_help` share.
- The help tools (`search_remote_support`, `read_remote_support_article` and `report_remote_support_outcome`) share an allowance of their own: 30 a minute, with a burst of 10.

## Time per call

A call has 90 seconds to finish. For anything longer, use a background job. See "Long-running commands and background jobs".

## Computers

Each person can have up to 5 computers. To add another, remove one in the dashboard. See "Sign in and connect a computer".

## Plans and billing

The relay has no monthly quota and no usage meter, so there is no monthly allowance to run out of. It is invite-only today. Paid plans are planned, and there are none yet.

## Other limits

- Each background job keeps the last 1 MiB of output, and at most 8 run at once.
- The dashboard's Activity page shows your last 200 calls.
