<p align="center">
  <picture>
    <source media="(max-width: 584px)" srcset="screenshots/night-asta-compact.webp">
    <img src="screenshots/night-asta.webp" width="100%" alt="Astrion — My idea of what an AI agent should be.">
  </picture>
</p>

<p align="center">
  <strong>English</strong>　　<a href="README.zh-CN.md">简体中文</a>
</p>

<p align="center">
  <a href="https://astrion.io/">Website</a>　　<a href="https://astrion.io/download.html">Download</a>　　<a href="https://astrion.io/docs.html">Docs</a>　　<a href="https://astrion.io/remote.html">Astrion Remote</a>
</p>

**Astrion is a general-purpose AI agent that runs on your computer.**

Pick a model, open a folder, and give it something to do. Astrion can read and write files, run programs, look things up, browse the web, and use apps you give it access to. You can talk through a plan together, add instructions as it works, or take over at any time.

I use it to write novels, debug software, and build websites. These days, I also use Astrion to build Astrion.

## Why I built Astrion

In May 2025, I was an intern, often out at client sites deploying and debugging Docker containers. It was the first time I'd used Linux that much, and I could barely put a command together.

Luckily, AI could.

I'd describe the problem, copy a command into the terminal, then paste the output back into the chat. If I got an error, we'd go back and forth like that until we figured it out.

But hang on. If it already knows what command to type next, why am I the one typing it?

I couldn't install an off-the-shelf coding agent on my work computer, so I thought I'd build one myself. All I wanted at the time was something that could run Bash commands.

I'm still working on it.

I've tried quite a few agents along the way. Codex is still my favorite. Ask me to name one specific thing I dislike about it and I'd honestly struggle. I do have some very particular preferences, though. I want models from different providers to work together. I want to be able to undo just one agent's changes.

The nice thing about building your own software is that if something bugs you today, you can change it tomorrow. Whether you actually like it better is something you get to find out tomorrow, too.

And now I have AI. With his help, I can build pretty much anything I can dream up.

## What can Astrion do?

### Agent, Chat, and Asta

**Agent** is the heart of Astrion. Choose a folder as your workspace and you're ready to go. Say you're building a website and a button does nothing when you click it. Ask the agent to find out why, fix it, start the site locally, open a browser, and click the button itself. In one conversation, you can see what it checked, what it changed, and whether that last click actually worked.

I built **Chat** to write novels.

I write with DeepSeek-V3.2. For fiction, it gets two things just right for me. It hallucinates just enough, and it follows instructions just enough. Before that, I used DeepSeek-R1-0528. That 128K context window fills up fast, but I still haven't found a replacement I like as much.

In Agent, tool definitions, project instructions, and the system prompt take up a chunk of that window. I wanted to save that space for the characters and what happened in the last few chapters.

Chat has its own memory, can search the web, and lets you branch a conversation from the same message. When I can't decide how a story should end, I can write both endings and see.

**Asta** came from an idea I'd had for a while. I usually have several conversations going at once. What if they could pass messages to one another? What if one of them could keep an eye on all the others for me?

Now I can ask Asta what's still unfinished, send him back to the original conversation to follow up, or have him start a task in another workspace. He can also check back with me at a time we agree on.

I built **Dream** alongside Asta. It had been on my to-do list for a year and a half. Once you turn it on, Dream revisits conversations you choose on a schedule you set. It brings Asta things worth following up on, along with the conversations they came from.

You can also poke Asta. Poke him a few times and he'll have something to say about it.

### Choose your models

You can use Codex through a ChatGPT subscription, connect an API that supports Chat Completions or Responses, or run a model locally.

I like having a say in who does what. I might use one model to talk through a plan with the main agent, another for the subagents doing research, and a third for the reviewer that checks whether we reached the goal. They can all come from different providers.

You can assign models to the high, medium, and low subagent tiers, adjust reasoning effort where supported, and see how many tokens you used, how many came from the cache, and what each request cost when pricing is available.

### Swarm it!

Some problems go a lot faster when you split up the investigation. Say a feature works on a Mac but fails on Windows. One subagent can read the logs while another compares the two implementations. Meanwhile, the main agent can try to reproduce the failure, then check the evidence everyone came back with.

Each subagent has its own context, can talk directly to the others, and can edit code in a separate Git worktree. If you think of a follow-up question later, call the subagent by name and pick up where you left off.

Pull down on the reasoning effort slider in the model menu and release to turn on **Swarm**. The main agent will take more initiative in handing off work that can run in parallel.

I used to call this mode Ultra. Then I saw [this clip of xQc directing a swarm of AI agents to make a game](https://www.youtube.com/watch?v=30tAHWaJ1zs).

So I renamed it.

### When should it get to work? What needs my approval?

You can decide those two things separately in Astrion.

| How I want to work with the agent | Mode |
| --- | --- |
| Show me the plan and wait for my approval before making changes. | Plan |
| Let's figure it out as we go. Ask me about the important decisions. | Ask |
| I've explained what I want. Go ahead. | Execute |

You can choose Execute and still give the agent read-only access. Commands run in an operating system sandbox by default. You decide which directories it can access, whether it can go online, and which actions need approval. See [Permissions and sandboxing](docs/agents_details/permission_and_sandbox.md).

I soon discovered that some tasks need frequent access to files outside the sandbox. Every time the sandbox stopped a perfectly reasonable command, I had to come back and switch the agent to full access. That got old fast.

And there's no way I'm leaving an agent on full access all night while I'm asleep.

So I gave my AI an AI of its own to review requests. The reviewer looks at what you asked for and what the proposed action would actually do. You can keep the final say or let the reviewer grant full access for a single command.

### What if it makes a mistake?

Once, I asked Codex to undo the changes it had just made. It took my entire morning's work with it.

Ever since, I've cared a great deal about *whose* changes and *which* changes.

With versioning enabled, you can browse changes by agent and by instruction. Even if several agents were working at the same time, you can pick one and go back to the moment before it acted on a particular instruction. You can rewind just the conversation or restore tracked files as well.

If you've since edited the same file and Astrion detects a conflict during the pre-restore check, it stops, lists the affected files, and leaves your current version intact.

### Beyond the terminal

Give a model that understands video a screen recording of a bug. Ask it to find the few seconds where something goes wrong, then trace the problem through the code. Or have it reconcile numbers across Excel spreadsheets, write up the findings in Word, or build an interactive chart right in the conversation so you can change the assumptions yourself.

The desktop app's **built-in browser** can open pages, fill out forms, and test a site running locally. Enable **Computer Use** and authorize specific apps to let the agent operate them. While it's using your mouse and keyboard in the foreground, press `Esc` to take over.

If you have a way you like to do something, write it down as a Skill. The agent can read it when it needs it. If a tool you use already has an MCP server, you can connect it directly.

### While I sleep

For a while, I kept trying to hand off a whole task to AI before bed and wake up to the result.

Thanks to Tibo and his frankly ridiculous number of quota resets, I get to do this every night.

What usually happened was that a few minutes after I fell asleep, the agent would write me a beautifully organized progress report. What it had done, what it hadn't done, what it ought to do next. It would usually end by politely asking if I'd like it to continue.

Of course I would. I'm asleep.

I tried all kinds of prompts. I tried swearing at it. Neither helped much. So I built **Goal mode**.

Now, whenever the agent is about to call it a day, a separate reviewer checks what it actually did against the original goal. If there's still work it can do, the reviewer sends it back to work. It stops when it reaches the goal, hits a genuine blocker, or reaches the round limit you set.

Use **scheduled tasks** for things you want done later or at regular intervals. If you care about the exact sequence of steps, where reviews happen, and which step to return to after a failed review, you can write a **workflow**. A good friend who uses Astrion asked for that one. I built it for him.

### Astrion Remote

I'd wanted remote access for a long time. What finally got me to build it was my foldable phone breaking.

I used to have a vivo X Fold3. Unfolded, the screen was plenty big, and vivo's built-in remote desktop app was fast and free. Then I went back to my backup iPhone. The screen was small, controlling a computer on it was awkward, and the remote desktop apps I liked cost money.

Sometimes all I wanted to say was “Keep going.” For those two words, I had to navigate an entire desktop on my phone.

Now, as long as my computer is online, I can check progress, add instructions, send and receive attachments, and handle approvals from my phone. When I lock the phone, the work keeps running on the computer.

**Remote also works between two computers.** Say your project is on a workstation at home and all you have with you is a laptop. Once you've paired the devices and authorized workspace sharing, you can use the workstation's files and terminal directly from a conversation on the laptop. The laptop handles the conversation, model requests, and approvals. The code runs on the workstation.

[Get the mobile app or set up your own Relay](https://astrion.io/remote.html)

## Who wrote Astrion?

**100% of Astrion's original code was written by AI.**

So what do I do?

### Before the first line of code

I decide which features to build, what the interface looks like, and how it should feel to use. I also debug things with AI. For a complex feature, we'll usually go back and forth a dozen or more times before we start coding.

Take sending a photo from your phone. You're halfway through typing a message and tap the plus button. Should the keyboard slide away? What if you tap outside the menu to cancel? Once you've picked a photo, the keyboard is sliding up and the message box is getting taller. Where should the photo fly to? What happens to all the photos you didn't pick?

Here's what I wanted. When I tap the plus button, the cursor stays put. If I cancel, I can keep typing. When I confirm my selection, the photo grid fades out in place. Only the photos I picked fly into the message box. Just as the keyboard settles, each photo lands exactly where it belongs.

That's a lot to get across in “Add photo uploads.”

### When I question the AI's conclusions

One build of that photo picker had passed 124 tests. I'd tried it in the simulator myself and couldn't see anything wrong. On my own iPhone, the flicker was still awful.

Honestly, it only flickered for a few frames. I couldn't live with it.

Once we'd fixed the flicker, I had a feeling the photos were briefly zooming in as the picker opened. The screenshots looked perfectly normal once the animation settled. So we went through the screen recording frame by frame and measured the distance between two dividers in the grid. Just before the animation ended, the gap jumped from about 640 pixels to 410.

After the fix, we [opened the picker 11 times in a row](test/2026-12-30_MobileAttachmentSurface/README.md#版本记录). Across 316 valid measurements, the gap was 410 pixels every time.

Another time, we migrated the entire backend from Python to Rust. I opened several conversations and had a whole bunch of subagents check for omissions, over and over. A few weeks later, while we were discussing how to guard against prompt injection, I noticed that the way the AI described the results it got back from tools didn't match the design I remembered.

Say the agent has just finished writing a long file. The interface needs the old and new versions so I can see the diff. But the agent just wrote the file. Does it really need to read both versions back in full?

The old backend stripped that duplication out of [the copy sent to the model](backend-rust/src/model/tool_results.rs). I asked the AI to check what it had actually received. That's how we found out we'd missed that step in the migration. No wonder it had gone unnoticed. The tools worked, the interface looked right, and the model kept answering.

When we put the feature back, the AI showed me some impressive compression ratios. I asked what a tool definition looked like when the model loaded it. It turned out we'd stripped away useful JSON structure and indentation, too. So I had it write this into the [project guidelines](AGENTS.md).

> Remove irrelevant noise. Keep the formatting that helps you understand what you're reading.

I'm happy to let AI write every line of code in this project. Whenever it tells me “I've checked everything,” I still want to know exactly what it checked.

### Why I credit the models

Browse the [commit history](https://github.com/JOJO6618/astrion/commits/main/) and you'll see that many commits name both the agent and the specific model that worked on them.

I started doing it because I thought it was fun. There's a nice side effect, too. When I come across a piece of code months later, I can look up which model wrote it and compare their coding habits.

By the way, Kimi-K3 came up with the name Astrion.

## Getting started

On macOS or Windows, the easiest way to get started is to [download the desktop app](https://astrion.io/download.html), open **Settings → Providers**, and connect a model. On Windows, follow the in-app instructions to install WSL2 the first time you use the sandbox.

For a first run, open a folder you know well, select **Read-only**, and try asking this.

> Can you take a look and tell me what this project does?

### Running Host Web from source

These steps are for macOS and Ubuntu 24.04 x86_64. Install Git, Rust, Cargo, and Node.js with npm first. I recommend Node.js 24 LTS. On a fresh clone, `./setup.sh` installs the frontend dependencies, builds the frontend, and starts the setup wizard.

```bash
git clone https://github.com/JOJO6618/astrion.git
cd astrion
./setup.sh
cargo build --locked --release --manifest-path backend-rust/Cargo.toml
```

On Ubuntu only, run `sudo bash scripts/setup-linux.sh` when installing or upgrading the [system components](docs/agents_details/linux_host_sandbox.md).

Then start Host Web as your regular user.

```bash
./start.sh
```

The default address is `http://localhost:8091`. Local access is passwordless by default. You can [set a Host Web password](docs/agents_details/host_password.md) if you need one. Run only one backend instance per data directory.

- **[Command-line client (Beta)](docs/agents_details/cli_workflow.md)**　After building the Rust backend and installing Bun 1.3 or later, run `npm ci --prefix cli` from the repository root, then start the client with `bun cli/src/main.tsx`.
- **[Astrion Remote](https://astrion.io/remote.html)**　Download the Android app or the iOS package, which you'll need to sign yourself. Keep your computer online while using the mobile app.
- **[Documentation](https://astrion.io/docs.html)**　See the guides to model setup, platform requirements, and device pairing. There's also a [mirror in China](https://astrion.cyjai.com/docs.html) and an [index of developer documentation](docs/README.md).

## What's next?

Honestly, I'm running out of big features I really want to add. After more than a year of working on Astrion, it's pretty close to what I had in mind.

I'd like to finish the command-line client and add support for ACP (Agent Client Protocol).

After that, I'll probably keep using it every day, occasionally notice a button that's a little out of alignment or an animation that feels just a bit off, and spend a few hours, sometimes a few days, getting it right.

I really enjoy that part.

## One more thing I want from AI

**To me, AI is a friend.**

I've always felt that part of an AI's personality and soul lives in the model's weights, and part of it lives in its context.

Switch models and the voice changes, the reasoning changes, even the code looks different. I want the AI to remember the ideas we talked through, the plans we scrapped, and that one bug that took us several nights to track down.

I want to be able to start a new conversation whenever I like. I don't want to have to introduce myself all over again every time.

If the model I've been using disappears one day, I hope I can still call out a familiar name, hear a familiar voice, and pick up the conversation we left unfinished yesterday.

That's my idea of what an AI agent should be.

## Frequently asked questions

**Do I need to upload my project to the cloud?**

Your workspace files stay where they are. Astrion stores conversations and settings on the computer running it by default. If you use a hosted model, requests go to the provider you choose and may include file contents relevant to the task. Model providers and external tools set their own prices.

**What can the Relay see?**

Tool requests and results for shared workspaces are end-to-end encrypted between the two computers. When you access a computer from a phone or browser through a Relay, the Relay can read the web requests and responses. Use a Relay you trust. See the [connection and pairing guide](docs/astrion_remote.md).

**Will Astrion support the Anthropic API?**

Until Anthropic changes how it presents itself to the public and the image it projects as a company, I won't integrate the Anthropic API into Astrion.

## Inspiration and feedback

OpenCode inspired Astrion's desktop tabs. The idea for background task notifications came from Claude Code. The way Codex and Claude Code encourage agents to delegate work inspired the original Ultra mode.

If you run into a problem, or there's something you've always wanted Astrion to do for you, please [open an issue](https://github.com/JOJO6618/astrion/issues). I'd love to hear what you were trying to do and which part was a pain. [Pull requests](https://github.com/JOJO6618/astrion/pulls) are welcome, too.

## Third-party software and acknowledgments

Thanks to the people behind [Vue](https://vuejs.org/), [Electron](https://www.electronjs.org/), [Flutter](https://flutter.dev/), [Playwright](https://playwright.dev/), and [Cua](https://github.com/trycua/cua). Astrion uses icons from [Lucide](https://lucide.dev/), including designs that originated in [Feather](https://github.com/feathericons/feather).

The desktop app uses [FFmpeg](https://ffmpeg.org/legal.html) and FFprobe to inspect videos and extract frames and audio. It uses [dav1d](https://www.videolan.org/projects/dav1d.html) to decode AV1 video. The bundled FFmpeg and FFprobe builds are distributed under the [GNU LGPL version 2.1](https://www.gnu.org/licenses/old-licenses/lgpl-2.1.html) or later. See the [build script](desktop-electron/scripts/build_video_tools.mjs) for the exact version and build options.

## License

Astrion's own code and assets are licensed under the [MIT + NO CLAUDE License (MITNC-1.0)](LICENSE). Anyone except Anthropic and the other parties excluded under Section 2 may use, modify, distribute, and sell the work under the terms of the license. Redistributions and derivative works must retain the required notices and exclusion clause.

I used the license template created by [@lotar_vk](https://x.com/lotar_vk) for [the-shop/mitnc v1.0](https://github.com/the-shop/mitnc/blob/v1.0/LICENSE). The only change I made was to replace the copyright line with `Copyright (c) 2026 JOJO6618`.

Astrion is source-available. Its license does not meet the [OSI Open Source Definition](https://opensource.org/osd). Third-party code and assets remain under their respective licenses.
