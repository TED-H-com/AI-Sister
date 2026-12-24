// Run the site player with a monotonic clock. No real timers or network.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { runInNewContext } from "node:vm";

function element(dataset = {}) {
  const handlers = new Map();
  return {
    dataset,
    addEventListener: (name, listener) => handlers.set(name, listener),
    emit: (name) => handlers.get(name)(),
  };
}

for (const path of ["index.html", "en/index.html"]) {
  const html = readFileSync(new URL("../site/" + path, import.meta.url), "utf8");
  const tourHTML = html.split("data-tour>")[1].split("</section>")[0];
  const slides = [...tourHTML.matchAll(/<article( hidden)?>/g)].map(() => element());
  assert.equal(slides.length, 12);
  const play = element({ pause: "pause", restart: "restart" });
  play.textContent = "play";
  const seek = element();
  seek.max = tourHTML.match(/type="range" min="0" max="(\d+)"/)[1];
  assert.equal(seek.max, "180");
  const prev = element(), next = element(), output = element();
  const controls = { "[data-play]": play, "[data-prev]": prev, "[data-next]": next, input: seek, output };
  const tour = { querySelector: key => controls[key], querySelectorAll: () => slides };
  const document = { ...element(), querySelector: key => key === "[data-tour]" ? tour : null, querySelectorAll: () => [] };
  let now = 0, repaint = null;
  runInNewContext(readFileSync(new URL("../site/site.js", import.meta.url), "utf8"), {
    HTMLImageElement: class {}, document, window: element(), performance: { now: () => now },
    setInterval(fn) { assert.equal(repaint, null); repaint = fn; return 1; },
    clearInterval() { repaint = null; },
  });
  const visible = () => slides.flatMap((slide, i) => slide.hidden ? [] : [i]);
  assert.deepEqual(visible(), [0]);
  assert.equal(prev.disabled, true);
  play.emit("click");
  for (let i = 0; i < slides.length; i++) {
    now = i * 15000;
    repaint();
    assert.deepEqual(visible(), [i]);
  }
  assert.equal(next.disabled, true);
  now = 180000;
  repaint();
  assert.equal(output.textContent, "3:00 / 3:00");
  assert.equal(repaint, null);
  play.emit("click");
  assert.deepEqual(visible(), [0]);
  now += 30500;
  document.hidden = true;
  document.emit("visibilitychange");
  assert.deepEqual(visible(), [2]);
  assert.equal(repaint, null);
  seek.value = "60";
  seek.emit("input");
  next.emit("click");
  assert.deepEqual(visible(), [5]);
  prev.emit("click");
  assert.deepEqual(visible(), [4]);
  console.log(path, "12 chapters, 180 seconds, playback and seeking OK");
}
