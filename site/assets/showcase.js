(() => {
  const reduced = matchMedia("(prefers-reduced-motion: reduce)");
  for (const part of document.querySelectorAll("[data-needs-script]")) part.hidden = false;

  // Behind the hero: one lane for each agent. All lanes end at the TPUI window, and light runs along
  // them like messages. Lanes near the pointer light up.
  const hero = document.querySelector(".hero");
  const canvas = hero.querySelector(".lanes");
  const screen = hero.querySelector(".demo");
  const paint = canvas.getContext("2d");
  const still = document.createElement("canvas").getContext("2d");
  const POINTS = 56;
  const REACH = 230;
  const AMBER = "255 180 60";
  const TEAL = "110 235 214";
  const BLUE = "130 170 255";
  let lanes = [];
  let width = 0;
  let height = 0;
  let near = false;
  let frame;
  let start;
  const pointer = { x: 0, y: 0, glow: 0, over: false };

  // The same page always gets the same lanes.
  let seed = 7;
  function random() {
    seed = (seed * 16807) % 2147483647;
    return seed / 2147483647;
  }

  // A higher `dim` keeps the light low until the lane is past the text.
  function lane(from, to, bend, dim) {
    const xs = new Float32Array(POINTS);
    const ys = new Float32Array(POINTS);
    for (let i = 0; i < POINTS; i++) {
      const t = i / (POINTS - 1);
      const [a, b, c, d] = [(1 - t) ** 3, 3 * t * (1 - t) ** 2, 3 * t * t * (1 - t), t ** 3];
      xs[i] = a * from.x + b * bend[0].x + c * bend[1].x + d * to.x;
      ys[i] = a * from.y + b * bend[0].y + c * bend[1].y + d * to.y;
    }
    const color = [BLUE, BLUE, AMBER, TEAL][Math.floor(random() * 4)];
    return { xs, ys, color, dim, period: 5 + 7 * random(), offset: random(), length: 5 + 6 * random() };
  }

  // The place at a fraction of the way between two points of a lane.
  function at({ xs, ys }, point) {
    const i = Math.min(Math.floor(point), POINTS - 2);
    const part = point - i;
    return [xs[i] + (xs[i + 1] - xs[i]) * part, ys[i] + (ys[i + 1] - ys[i]) * part];
  }

  function stroke(context, { xs, ys, color }, i, alpha, size) {
    context.strokeStyle = `rgb(${color} / ${alpha})`;
    context.lineWidth = size;
    context.beginPath();
    context.moveTo(xs[i], ys[i]);
    context.lineTo(xs[i + 1], ys[i + 1]);
    context.stroke();
  }

  function layout() {
    const box = hero.getBoundingClientRect();
    const target = screen.getBoundingClientRect();
    const scale = Math.min(devicePixelRatio, 1.5);
    width = box.width;
    height = box.height;
    canvas.width = still.canvas.width = Math.round(width * scale);
    canvas.height = still.canvas.height = Math.round(height * scale);
    paint.setTransform(scale, 0, 0, scale, 0, 0);
    still.setTransform(scale, 0, 0, scale, 0, 0);
    const left = target.left - box.left;
    const top = screen.offsetTop;
    const right = left + target.width;
    const bottom = top + target.height;
    seed = 7;
    lanes = [];
    const above = Math.round(Math.min(34, Math.max(14, width / 40)));
    for (let i = 0; i < above; i++) {
      const u = (i + 0.5) / above;
      const from = { x: width * (u * 1.7 - 0.35), y: -20 };
      const to = { x: left + target.width * (0.04 + 0.92 * u), y: top + 4 };
      lanes.push(lane(from, to, [{ x: from.x, y: top * 0.62 }, { x: to.x, y: top * 0.42 }], 4));
    }
    for (const side of [-1, 1]) for (let i = 0; i < 13; i++) {
      const u = (i + 0.5) / 13;
      const edge = side < 0 ? left : right;
      const from = { x: side < 0 ? -20 : width + 20, y: height * (0.16 + 0.86 * u) };
      const to = { x: edge, y: top + (bottom - top) * (0.06 + 0.88 * u) };
      const middle = (from.x + to.x) / 2;
      lanes.push(lane(from, to, [{ x: middle, y: from.y }, { x: middle, y: to.y }], 1.4));
    }
    still.clearRect(0, 0, width, height);
    for (const line of lanes) {
      for (let i = 0; i < POINTS - 1; i++) stroke(still, line, i, 0.05 + 0.32 * (i / POINTS) ** (line.dim / 2 + 1), 1);
    }
  }

  function draw(now) {
    start ??= now;
    const seconds = (now - start) / 1000;
    pointer.glow += ((pointer.over ? 1 : 0) - pointer.glow) * 0.08;
    paint.clearRect(0, 0, width, height);
    paint.drawImage(still.canvas, 0, 0, width, height);
    paint.globalCompositeOperation = "lighter";
    for (const line of lanes) {
      if (pointer.glow > 0.02) for (let i = 0; i < POINTS - 1; i++) {
        const distance = Math.hypot(line.xs[i] - pointer.x, line.ys[i] - pointer.y);
        if (distance < REACH) stroke(paint, line, i, 0.55 * pointer.glow * (1 - distance / REACH) ** 1.5, 1.3);
      }
      // Each message speeds up on its way and fades in from the edge.
      const head = ((seconds / line.period + line.offset) % 1.35) ** 1.6 * (POINTS - 1);
      const from = Math.max(0, head - line.length);
      const to = Math.min(head, POINTS - 1);
      if (to - from < 0.05) continue;
      const [x0, y0] = at(line, from);
      const [x1, y1] = at(line, to);
      const trail = paint.createLinearGradient(x0, y0, x1, y1);
      trail.addColorStop(0, `rgb(${line.color} / 0)`);
      trail.addColorStop(1, `rgb(${line.color} / ${0.06 + 0.9 * (to / POINTS) ** line.dim})`);
      paint.strokeStyle = trail;
      paint.lineWidth = 2;
      paint.beginPath();
      paint.moveTo(x0, y0);
      for (let i = Math.ceil(from); i < to; i++) paint.lineTo(line.xs[i], line.ys[i]);
      paint.lineTo(x1, y1);
      paint.stroke();
    }
    paint.globalCompositeOperation = "source-over";
  }

  function run(now) {
    draw(now);
    frame = requestAnimationFrame(run);
  }

  function wake() {
    cancelAnimationFrame(frame);
    if (!near || document.hidden) return;
    if (!reduced.matches) frame = requestAnimationFrame(run);
    else {
      paint.clearRect(0, 0, width, height);
      paint.drawImage(still.canvas, 0, 0, width, height);
    }
  }

  new ResizeObserver(() => {
    layout();
    wake();
  }).observe(hero);
  new IntersectionObserver(([entry]) => {
    near = entry.isIntersecting;
    wake();
  }).observe(hero);
  hero.addEventListener("pointermove", event => {
    if (event.pointerType === "touch") return;
    const box = hero.getBoundingClientRect();
    pointer.x = event.clientX - box.left;
    pointer.y = event.clientY - box.top;
    pointer.over = true;
  });
  hero.addEventListener("pointerleave", () => pointer.over = false);
  document.addEventListener("visibilitychange", wake);
  reduced.addEventListener("change", wake);

  // Filtering. Tiles that stay glide to their new places where the browser can animate it.
  const filter = document.querySelector(".filter");
  const buttons = [...filter.children];
  const grid = document.querySelector(".tiles");
  const tiles = [...grid.children];
  const top = document.querySelector(".top");

  function apply(topic) {
    for (const button of buttons) button.ariaPressed = String(button.dataset.topic === topic);
    for (const tile of tiles) tile.hidden = topic !== "" && tile.dataset.topic !== topic;
  }

  function choose(topic) {
    if (reduced.matches || !document.startViewTransition) return apply(topic);
    const name = tile => {
      const { top: from, bottom } = tile.getBoundingClientRect();
      if (!tile.hidden && bottom > 0 && from < innerHeight) tile.style.viewTransitionName = `tile-${tiles.indexOf(tile)}`;
    };
    tiles.forEach(name);
    top.style.viewTransitionName = "top";
    document.startViewTransition(() => {
      apply(topic);
      tiles.forEach(name);
    }).finished.finally(() => {
      for (const named of [...tiles, top]) named.style.viewTransitionName = "";
    });
  }

  for (const button of buttons) button.onclick = () => {
    if (button.ariaPressed !== "true") choose(button.dataset.topic);
  };

  // A link to a tile that the filter hides shows every tile again.
  document.addEventListener("click", event => {
    const link = event.target.closest?.('a[href^="#"]');
    const target = link && document.getElementById(link.hash.slice(1));
    if (target?.closest(".tile[hidden]")) apply("");
  });

  // The chosen theme opens from the pointer, or from the middle for the keyboard.
  const desks = document.querySelector(".desks");
  let press;
  desks.addEventListener("pointerdown", event => press = event);
  desks.addEventListener("keydown", () => press = undefined);
  desks.addEventListener("change", () => {
    const box = desks.getBoundingClientRect();
    desks.classList.add("picked");
    desks.style.setProperty("--x", press ? `${press.clientX - box.left}px` : "50%");
    desks.style.setProperty("--y", press ? `${press.clientY - box.top}px` : "50%");
  });

  // Both start charts race in real time: a bar takes as long to fill as the start it stands for.
  const charts = document.querySelector(".charts");
  const replay = charts.querySelector(".replay");
  function race() {
    for (const row of charts.querySelectorAll("[data-ms]")) {
      row.querySelector("rect").animate([{ transform: "scaleX(0)" }, { transform: "none" }], { duration: Number(row.dataset.ms) });
    }
  }
  replay.onclick = race;
  replay.hidden = reduced.matches;
  reduced.addEventListener("change", () => replay.hidden = reduced.matches);
  const seen = new IntersectionObserver(([entry]) => {
    if (!entry.isIntersecting) return;
    seen.disconnect();
    if (!reduced.matches) race();
  }, { threshold: 0.4 });
  seen.observe(charts);
})();
