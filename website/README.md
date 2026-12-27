# The Stretched X website

One page that opens with a film. The film is not a video: [Three.js](https://threejs.org) draws it live, and there are no models from elsewhere or sound files behind it. It starts in 16:9 and then switches to 4:3 stretched, as a game does: less at the sides, and everything a third wider.

You need Node.

```bash
npm ci
npm run dev      # http://localhost:5173
npm run build    # dist/, plain files for any web host or folder
```

The site is on Cloudflare Pages, in the project `stretchedx`. Publishing is done by hand:

```bash
npm run deploy
```

It reads `CLOUDFLARE_API_TOKEN` and `CLOUDFLARE_ACCOUNT_ID` from `~/.config/.wrangler/stretchedx.env`. The token needs to edit Cloudflare Pages. Keep that file out of the repository.

Add `?t=12.7` to the address to hold one moment of the film. `film(t)` in `src/film.js` gives the camera for any second, so a still always looks the same.

| File | What it is |
| --- | --- |
| `index.html`, `src/style.css` | The page and its words |
| `src/film.js` | The script: shots, cuts and captions |
| `src/world.js` | The hall and its light |
| `scripts/figure.js` | Who stands in it. After a change, `npm run figure` makes `src/figure.bin` again |
| `src/figure.js` | Unpacks that file |
| `src/target.js` | What a click on the picture does |
| `src/picture.js` | Reflections, glow, pixels and the stretch |
| `src/sound.js` | The sound. It is on, but browsers hold it back until the first click, tap or key |
| `src/main.js` | Playing, scrolling, the slider and the download links |

- **Downloads** need no change for a release. The links go to the newest release, and straight to its file once GitHub's API answers. A release whose `latest.json` was deleted is passed over. They look for names that end in `-windows-x64-setup.exe` and `-linux-x64.tar.gz`.
- **`public/404.html`** has to stay. Without it Cloudflare answers for a missing file with the home page, and can keep that as the file for hours.
- **Reduced motion** skips the film and shows its last shot. Without WebGL the page shows `public/still.jpg`.
- `public/icon.svg` and `public/app.png` are copies from `assets/` and `docs/design/`.
- The address `https://stretchedx.jamezrin.com` is written in the head of `index.html`, because sites that show previews want a full one. Change it there if the site moves.
- The figure's head is 12 pixels wide in the film because the grid of pixels is drawn that way. 12 to 16 is what stretching 4:3 over 16:9 does.
