---
id: long-running-commands-and-background-jobs
title: Long-running commands and background jobs
summary: A call is cut off after 90 seconds. For anything longer, the AI app starts a background job and reads its output later.
tags: jobs, background, still running, call_id, get_tool_result, job_start, job_output, job_list, job_cancel, timeout, long running, 90 seconds, command took too long, build, deadline
---
A single call through the relay has to finish within 90 seconds. If it does not, the AI app is told "The command took too long."

For a long command, such as an update, a build or a download, the AI app should start a background job instead.

## Calls that take more than 12 seconds

A call that has not finished after 12 seconds answers "still running" with a `call_id`. That is not an error: the call goes on. A call waiting at an Allow dialog can answer sooner, at 10 seconds, saying it is waiting for you, with a `call_id` too. The AI app reads the result with `get_tool_result` and the `call_id`, and must not send the call again. `list_remote_tool_calls` lists the calls still held. The 90-second limit still applies to the call itself.

## How a job works

1. The AI app calls `job_start` with the command. It answers at once with a job id, after waiting a couple of seconds for early output.
2. The AI app calls `job_output` with the job id to read the state and the output. Passing the `offset` of the last answer returns only what is new. `wait_seconds` waits for new output or the end.
3. `job_list` lists the jobs. `job_cancel` stops one.

## Good to know

- Jobs ask for approval like a terminal command. `job_start` is decided by your rules exactly as `start_process` is.
- A job keeps running if the connection to the relay drops and comes back. Read the same `offset` again and you get the same bytes.
- A job ends when vrelay stops or restarts, such as in an update. A job still running after 12 hours is stopped.
- Each job keeps the last 1 MiB of output. At most 8 jobs run at once, and 32 are kept. A finished job is forgotten an hour after it ends.
- A job's input is closed. For a program that needs typing, use a terminal session instead.
- `vrelay pause` refuses job calls but does not stop jobs that are already running.
- Pass the `device` argument to run the job on another of your computers.
