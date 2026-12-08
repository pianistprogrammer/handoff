# Demo data for screenshots

`mock.js` replaces the Tauri backend with fictional sessions so screenshots contain no real data.

```sh
mkdir /tmp/handoff-demo && cp ui/* docs/demo/mock.js /tmp/handoff-demo/
sed -i '' 's|<script src="app.js">|<script src="mock.js"></script><script src="app.js">|' /tmp/handoff-demo/index.html
cd /tmp/handoff-demo && python3 -m http.server 8766   # open http://localhost:8766
```
