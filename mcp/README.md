# Real MCP server

Lets ChatGPT, Claude, Gemini or any other AI that speaks MCP see and build in the project you have open in Real. It runs on your own Cloudflare account.

```
Your AI  ->  your Worker (/mcp/<key>)  <-  Real, on your computer
```

Real connects out to the Worker, so nothing on your computer is opened to the internet.

## Set it up

You need a free [Cloudflare](https://dash.cloudflare.com/sign-up) account. This works from a phone, and adds the bindings for you:

1. In the Cloudflare dashboard, open **Workers & Pages**, choose **Create**, then import a repository from GitHub.
2. Pick this repository. Keep the name `real-mcp` and leave the build settings as they are. The deploy command should be `npx wrangler deploy`.
3. Deploy. Later pushes to `main` update it.

Pasting the code into the dashboard editor doesn't work, because that leaves out the bindings.

From a computer with [Node.js](https://nodejs.org) 22 or newer, you can use `cd mcp && npm install && npx wrangler login && npm run deploy` instead.

Either way you get an address like `real-mcp.yourname.workers.dev`. Opening it should show the Real website, which is in the `site` folder. Then:

1. In Real, choose **View > Connect an AI**, press **Disconnect** if it is online, and put that address under **Server**.
2. Press **Copy link**. This also turns the connection on.
3. Add the link to the AI you use. The same link works for all of them, and there is no sign-in, so choose no authentication if you're asked.
4. Real shows a notification when an AI wants to connect. Press **Approve** or **Cancel**. Nothing the AI asks for runs before you approve it.

| AI | Where to add the link |
|---|---|
| ChatGPT | On chatgpt.com, open **Settings > Apps** (called **Connectors** in some versions). Turn on **Developer mode** under **Advanced settings**, then create an app with the link. Which plans can use tools that make changes varies, so check yours |
| Claude | On claude.ai, open **Settings > Connectors** and choose **Add custom connector** |
| Gemini | On gemini.google.com, open **Connected Apps** in the settings and choose **Add a custom app**. Google limits this to some accounts and countries |

Add it on the website first. On a phone, open the website in your browser and ask for the desktop site if you can't find the setting. These menus change often.

For command line tools:

```
claude mcp add --transport http real <link>
gemini mcp add --transport http real <link>
```

Then ask for something, such as "build a small house in Real and check how it looks" or "add a blue torch flame in Real".

## Tools

| Tool | What it does |
|---|---|
| `get_scene` | Lists the objects with their position, size, color and modifiers |
| `roblox_car` | The Luau code that makes a finished car drive in Roblox, with springs, steering and doors that open |
| `python` | Blender-style Python for detailed models of hundreds of parts, with shaping tools for skins, sheet metal, pipes, cuts, and panels, seams, bolts and letters on curved surfaces. You watch it grow part by part, and the AI can change its last script instead of sending it again |
| `how_to` | How a skilled modeler builds vehicles, buildings, creatures, props, furniture, nature and aircraft. Techniques, no ready-made models |
| `proportions` | Real measurements, and what is too long, too high or in the wrong place on the model |
| `blueprint` | Drawings to scale from the side, front, back side and top |
| `build` | Up to 200 steps at once: meshes, sculpting with blended colors and fur, bodies, tracks, textures, effects, animation and lighting. Answers with a picture and a list of floating parts and holes. One call is one undo |
| `script` | Runs a short program that makes up to 5000 steps. It can only build: no files, no internet, and it is stopped if it runs too long |
| `check_model` | Finds parts that float, holes and meshes turned inside out |
| `look_around` | Pictures from several sides, or from any spot, without moving your view |
| `screenshot` | A picture of the 3D view, at any moment of an animation or effect |
| `find_sounds`, `sound` | Finds real recordings, layers them into a sound effect and puts it into the animation |
| `record_video` | Films the scene with sound, for you to save, and shows the AI moments from it |
| `add_reference`, `see_reference` | Pins a picture or video in the studio and looks at it. Files from the internet are fetched by the Worker, not by your device |
| `library` | Lists the ready-made textures, sounds, effects and motions |
| `undo`, `redo` | Steps back and forward |

The AI can't open, save or export files on your computer through this.

## Keep the link private

The link contains a random key, and anyone who has it can see and change your open project while Real is connected. If it gets out, press **New link** in Real and update the connector.

Real remembers the AIs you approve, by the name they give, until you remove them or make a new link. The name is only what the AI says it is, so keep the link itself private.

## Work on it

`npm run dev` runs it at `localhost:8787`, which Real also accepts as an address. `npm test` checks the protocol, and `npm run check` checks the types.
