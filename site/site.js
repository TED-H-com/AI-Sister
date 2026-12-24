(() => {
  "use strict";

  const hero = document.querySelector("[data-hero-persona]");
  const heroName = document.querySelector("[data-hero-persona-name]");
  const pickerName = document.querySelector("[data-picker-name]");
  const buttons = [...document.querySelectorAll("[data-persona]")];

  if (!(hero instanceof HTMLImageElement) || !heroName || !pickerName || buttons.length !== 17) {
    return;
  }

  // 中文頁與 en/ 共用這一支：替代文字的句型由各頁的 data-hero-alt 提供。
  const altTemplate = hero.dataset.heroAlt || "{name}";

  for (const button of buttons) {
    button.addEventListener("click", () => {
      const name = button.dataset.name;
      const image = button.querySelector("img");
      if (!name || !(image instanceof HTMLImageElement)) return;

      for (const candidate of buttons) {
        const selected = candidate === button;
        candidate.classList.toggle("selected", selected);
        candidate.setAttribute("aria-pressed", String(selected));
      }

      // 用按鈕裡那張圖已解析好的網址，不自己拼 ./assets/…：en/ 底下的相對路徑不同。
      hero.src = image.src;
      hero.alt = altTemplate.replace("{name}", name);
      heroName.textContent = name;
      pickerName.textContent = name;
    });
  }
})();

(() => {
  "use strict";
  const tour = document.querySelector("[data-tour]");
  if (!tour) return;
  const slides = [...tour.querySelectorAll("article")];
  const play = tour.querySelector("[data-play]");
  const prev = tour.querySelector("[data-prev]");
  const next = tour.querySelector("[data-next]");
  const seek = tour.querySelector("input");
  const time = tour.querySelector("output");
  const duration = Number(seek.max);
  const chapter = duration / slides.length;
  const label = play.textContent;
  let position = 0;
  let start = null;
  let timer;

  function render(seconds) {
    position = Math.max(0, Math.min(duration, seconds));
    const index = Math.min(slides.length - 1, Math.floor(position / chapter));
    slides.forEach((slide, i) => { slide.hidden = i !== index; });
    prev.disabled = index === 0;
    next.disabled = index === slides.length - 1;
    seek.value = String(Math.floor(position));
    const clock = Math.floor(position / 60) + ":" + String(Math.floor(position % 60)).padStart(2, "0");
    time.textContent = clock + " / 3:00";
    if (position === duration) {
      clearInterval(timer);
      start = null;
    }
    play.textContent = start !== null ? play.dataset.pause :
      position === duration ? play.dataset.restart : label;
  }

  function pause() {
    clearInterval(timer);
    if (start === null) return;
    const elapsed = (performance.now() - start) / 1000;
    start = null;
    render(elapsed);
  }

  play.addEventListener("click", () => {
    if (start !== null) return pause();
    if (position === duration) render(0);
    start = performance.now() - position * 1000;
    render(position);
    timer = setInterval(() => render((performance.now() - start) / 1000), 200);
  });
  function jump(seconds) {
    pause();
    render(seconds);
  }
  prev.addEventListener("click", () => jump((Math.min(slides.length - 1, Math.floor(position / chapter)) - 1) * chapter));
  next.addEventListener("click", () => jump((Math.floor(position / chapter) + 1) * chapter));
  seek.addEventListener("input", () => jump(Number(seek.value)));
  document.addEventListener("visibilitychange", () => { if (document.hidden) pause(); });
  window.addEventListener("pagehide", pause);
  render(0);
})();
