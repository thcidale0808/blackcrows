# Architecture

You define the states. The engine saves every change, and an event backend you
choose carries the work to agents on any machine.

This is the approved design. **Most of it is not built yet**; the
[README](../README.md) says what works today. Changing the design needs the
maintainer's approval first, as described in [CONTRIBUTING.md](../CONTRIBUTING.md).

## Approved choices

| # | Choice | Why | What it rules out |
| --- | --- | --- | --- |
| 1 | The store decides. The event backend only delivers. | Losing or repeating a message can never change a result. | Rebuilding state from the event backend alone |
| 2 | All traffic between the engine and workers uses the event backend, even on one machine. | There is one path to test, and nothing can quietly bypass it. | A direct function call as a shortcut |
| 3 | Commands from your app go straight to the engine, not through the event backend. | A person who clicks Approve needs an immediate yes or no. | Sending commands by publishing a message, at first |
| 4 | There are four message types. The fourth, **Control**, carries grants, answers and stops. | Without it, a job on another machine could not be cancelled. | A design with only Work, Report and Fact |
| 5 | A small job input travels with the grant. Large files go through a file store. Passwords and API keys are never sent. | A remote worker cannot open the engine's store. | Hiding job inputs and job tokens from whoever runs the message server. They can be seen there. |
| 6 | A run is in one state, with one job at a time. Many runs go in parallel. | It keeps the first version understandable. Linked child runs can come later. | Parallel branches inside one run, at first |
| 7 | The first release has one engine, with workers on any number of machines. | Several engines need a shared database server and much more testing. | Two engines sharing the work, at first |
| 8 | If a worker vanishes, the definition chooses: retry, or ask a person. | A retry is unsafe if the job may already have paid or sent something. | Always retrying automatically |
| 9 | Definitions declare typed inputs, typed results and visit limits. | Bad results are refused before they move a run, and agents cannot loop forever. | Free-form results, unless a field is declared as plain text |
| 10 | Every state done by a worker has a time limit and says where to go when it runs out. Waits for something outside use `check_every` and `wake_on`. | Slow is allowed, but nothing can hang silently. | Definitions with an open-ended agent or outside step |
| 11 | The worker host owns every process its agent starts. | Agents can outlive a host that was killed, and killing only the agent leaves its commands running. | Resuming a session while an old copy may still be working |
| 12 | Stopping a job or a host has a deadline. After it, the host gives up on the job and the engine offers it again. | Python code that never yields cannot be cancelled. | Waiting forever for a clean stop |
| 13 | Python asks Rust for work. Rust never calls Python. | Restarts and shutdown stay simple, and a busy Python worker keeps its lease. | Python callbacks inside the engine |

## The parts

```mermaid
flowchart LR
    app[Your app] -->|commands| engine[Engine]
    definition[Definition] --> engine
    engine <-->|reads and writes| store[(Store)]
    engine -->|Work, Control, Fact| events[Event backend]
    events -->|Report| engine
    events -->|Work, Control| host[Worker host]
    host -->|Report| events
    events -->|Fact| app
```

- **Your app** decides who a person is, then sends commands: submit, send an
  event, answer, pause, cancel and read.
- **The definition** describes states, transitions, roles and limits. It is
  checked when it is loaded.
- **The engine** decides, saves, sends saved messages, and watches timers,
  schedules, leases and limits.
- **The store** is the only source of truth. It holds runs, events, jobs, timers
  and messages waiting to be sent. SQLite comes first.
- **The event backend** only delivers. It runs in process by default. JetStream is
  the first backend for several machines.
- **The worker host** runs agents or plain functions, in the same program or on
  another machine.

## The store decides and the event backend delivers

For each command or report, the engine loads the run and decides what follows from
the role, the state and the rules. It then saves the event, the new state, any job
or timer, and the messages to send, in one transaction. Only then does it reply and
send the messages.

A crash therefore cannot leave a change that nobody acts on:

| Crash | What happens next |
| --- | --- |
| Before saving | The caller got no receipt, so it sends the command again with the same key. |
| After saving, before sending | On restart the engine finds the unsent message and sends it. A repeated command gets the first receipt. |
| After sending, before marking it sent | The message goes out twice, and the second claim is refused. |
| The worker stops | The message or the lease runs out, and the definition's choice for a vanished worker applies. |
| Before a report is saved | The worker repeats its report until the engine says it is recorded. |

A caller that gets no receipt must send again with the same key.

## Message types

| Type | Direction | Carries |
| --- | --- | --- |
| **Work** | Engine to any worker of one kind | An offer of a job |
| **Report** | Worker host to engine | Claims, lease renewals, session IDs, questions and results |
| **Control** | Engine to one worker host | Grants with the job input, answers, stops, and confirmation that a report was recorded |
| **Fact** | Engine to anyone who subscribes | What happened, for example for a live screen |

A new event backend maps these four types its own way and must pass a shared test
kit.

## Jobs and leases

An agent can work for hours, so a worker holds a job through a **lease** that it
keeps renewing. The proposed defaults are a lease of 2 minutes, renewed every 30
seconds.

1. The engine offers the job with a Work message.
2. A worker host claims it. The engine grants one claim, with the input and a job
   token, and refuses any other. The agent never receives the token.
3. The host renews the lease while the agent works. Each reply says to continue or
   to stop.
4. The host repeats the result until the engine confirms that it is recorded.

If the lease runs out, that attempt is closed for good and a late result from it is
refused. The definition then chooses between a new attempt and asking a person.

When an agent asks a question, it can stop and free its slot. The answer resumes
its saved session on the same machine. If no worker confirms the answer, the job is
offered again and a new session starts from the saved input and files.

The engine records each result once, but an agent may repeat work after a crash.
Each attempt has an ID, so that actions outside the engine can check for an earlier
one.

An agent running under the same user account as the engine could open the store
directly. Strong separation needs another account, a container or another machine.

## Time limits

A step may take minutes or days, but it always has a limit. Running out of time is
a normal transition to a state you choose.

| Limit | What it bounds | When it is reached |
| --- | --- | --- |
| `time_limit` | Total time in the state | The run moves to the state you chose. A running worker is told to stop, and a late result is refused. |
| `check_every` | How often to look at something outside | It looks again. "Not yet" is not a failure, a retry or a visit. |
| `retries` | Errors, such as an outside service being down | The run takes the same exit as the time limit, without waiting for it. |
| `max_visits` | How often a run can come back to a state | The run moves to the state you chose. |
| Lease | Silence from a worker | A new attempt, or a question to a person |

`wake_on` names an outside signal that means "look now". Losing the signal does no
harm, because the next look still happens.

The clock for a time limit is kept in the store:

- Repeated looks, retries and engine restarts never start it again.
- If a result and the time limit arrive together, the first one saved wins.
- If the engine was off when the limit passed, the limit applies at startup.
- It stops while the run is paused, waiting for a free slot or waiting for an
  answer, then continues from the same point.
- It keeps running when no worker is available at all, so that you find out.
- A state that waits for a person needs no limit, but can have one.

## Packages

Arrows point to what a package depends on.

```mermaid
flowchart TD
    python[Python package] --> engine
    cli[blackcrows command line] --> engine
    engine[blackcrows-engine] --> core[blackcrows-core]
    adapters[Adapters: stores, events, agents, files and memory] --> engine
    kit[Test kit] --> engine
```

| Package | Holds | Exists today |
| --- | --- | --- |
| `blackcrows-core` | Definitions, states, roles and the decide function | Empty crate |
| `blackcrows-engine` | Commands, message sending, timers, leases, limits, and the interfaces that adapters implement | Empty crate |
| Adapters | One package for each store, event backend, agent, and files or memory option. You install only what you use. | No |
| Test kit | A shared pass or fail suite for any new adapter | No |
| Command line | Run, inspect and start a worker | No |
| Python package | The engine for Python apps, with no Rust needed to install it | No |

The engine depends on the core, never the reverse. The core depends on nothing that
reaches outside, so it can be tested without a database or network. It never reads
the clock or creates random values: times and IDs are passed in. Automated checks
enforce both rules.
