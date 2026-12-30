(() => {
  const tour = document.querySelector("#tour");
  const link = document.querySelector(".tour-link");
  const reduced = matchMedia("(prefers-reduced-motion: reduce)");
  const play = tour.querySelector("[data-play]");
  const track = tour.querySelector(".track div");
  const clock = tour.querySelector(".clock");
  const pills = [...tour.querySelectorAll(".chapters button")];
  const chapters = [...tour.querySelectorAll(".chapter")];
  const steps = [...tour.querySelectorAll(".steps button")];
  const duration = step => Number(step.dataset.seconds);
  const total = steps.reduce((sum, step) => sum + duration(step), 0);
  const vibe = tour.querySelector(".vibe");
  const sound = vibe.querySelector(".sound");
  const audio = vibe.querySelector("audio");
  const orb = vibe.querySelector(".dock button");
  let playing = !reduced.matches;
  let visible = false;
  let chapter = 0;
  let current;
  let elapsed = 0;
  let offset = 0;
  let frame;
  let lastTime;
  let fade;
  let clip;

  // Assign sources on demand so reduced motion and unvisited chapters cost only a poster.
  function playback(video, run) {
    if (!run) {
      video.pause();
      return;
    }
    if (!video.hasAttribute("src")) video.src = video.dataset.src;
    video.play().catch(error => {
      if (error.name === "AbortError") return;
      // Autoplay may be blocked. Keep the poster and let the visitor start playback.
      if (video === clip && playing && visible && !document.hidden && video.paused) toggle();
    });
  }

  for (const demo of document.querySelectorAll(".demo")) {
    const video = demo.querySelector("video");
    const button = demo.querySelector("button");
    const expand = demo.querySelector("a");
    const progress = demo.querySelector("progress");
    let enabled = !reduced.matches;
    let onscreen = false;
    const refresh = () => playback(video, enabled && onscreen && !document.hidden);
    const update = () => {
      demo.classList.toggle("running", !video.paused);
      button.title = video.paused ? "Play demo" : "Pause demo";
      button.ariaLabel = button.title + ". " + video.ariaLabel;
    };
    if (document.fullscreenEnabled && demo.requestFullscreen) {
      expand.onclick = event => {
        if (event.metaKey || event.ctrlKey || event.shiftKey || event.altKey) return;
        event.preventDefault();
        if (document.fullscreenElement === demo) document.exitFullscreen();
        else demo.requestFullscreen().catch(() => location.assign(expand.href));
      };
      demo.onfullscreenchange = () => {
        expand.title = document.fullscreenElement === demo ? "Exit full screen" : "View full screen";
        expand.ariaLabel = expand.title + ". " + video.ariaLabel;
      };
    }
    update();
    button.hidden = false;
    button.onclick = () => {
      enabled = video.paused;
      refresh();
    };
    video.onplay = video.onpause = update;
    video.ontimeupdate = () => progress.value = video.currentTime / video.duration || 0;
    reduced.addEventListener("change", () => {
      enabled = !reduced.matches;
      refresh();
    });
    document.addEventListener("visibilitychange", refresh);
    new IntersectionObserver(([entry]) => {
      onscreen = entry.isIntersecting;
      refresh();
    }).observe(video);
  }

  function updateSound() {
    cancelAnimationFrame(fade);
    if (vibe.hidden || !visible || document.hidden || tour.classList.contains("paused") || sound.ariaPressed !== "true") {
      audio.pause();
    } else if (vibe.dataset.mode === "end") {
      const start = performance.now();
      const volume = audio.volume;
      function quiet(now) {
        audio.volume = volume * Math.max(0, 1 - (now - start) / 750);
        if (audio.volume > 0) fade = requestAnimationFrame(quiet);
        else audio.pause();
      }
      if (!audio.paused) fade = requestAnimationFrame(quiet);
    } else {
      audio.volume = 0.65;
      if (audio.paused) audio.play().catch(error => {
        if (error.name === "AbortError") return;
        sound.ariaPressed = "false";
        sound.textContent = "Sound unavailable";
      });
    }
  }

  function time(seconds) {
    const n = Math.floor(seconds);
    return `${Math.floor(n / 60)}:${String(n % 60).padStart(2, "0")}`;
  }

  function progress() {
    const position = offset + (reduced.matches ? Math.floor(elapsed) : elapsed);
    track.style.transform = `scaleX(${position / total})`;
    const value = `${time(position)} / ${time(total)}`;
    if (clock.textContent !== value) clock.textContent = value;
  }

  function tick(now) {
    if (!clip || clip.readyState >= HTMLMediaElement.HAVE_FUTURE_DATA) {
      elapsed += (now - (lastTime ?? now)) / 1000;
    }
    lastTime = now;
    if (elapsed >= duration(current)) {
      show(steps[steps.indexOf(current) + 1] ?? steps[0]);
    } else {
      progress();
      frame = requestAnimationFrame(tick);
    }
  }

  function sync() {
    cancelAnimationFrame(frame);
    lastTime = undefined;
    const asleep = !visible || document.hidden;
    tour.classList.toggle("asleep", asleep);
    tour.classList.toggle("playing", playing);
    play.ariaLabel = playing ? "Pause tour" : "Play tour";
    updateSound();
    if (clip) playback(clip, playing && !asleep);
    if (playing && !asleep) frame = requestAnimationFrame(tick);
  }

  function show(step) {
    const article = step.closest(".chapter");
    const previous = chapters[chapter];
    const focused = document.activeElement;
    const index = [...step.parentElement.children].indexOf(step);
    if (current) current.ariaPressed = "false";
    previous.hidden = previous !== article;
    pills[chapter].ariaPressed = "false";
    chapter = chapters.indexOf(article);
    pills[chapter].ariaPressed = "true";
    article.hidden = false;
    current = step;
    current.ariaPressed = "true";
    elapsed = 0;
    offset = steps.slice(0, steps.indexOf(step)).reduce((sum, item) => sum + duration(item), 0);
    for (const view of article.querySelectorAll(".view")) view.hidden = Number(view.dataset.view) !== index;
    if (clip) {
      clip.pause();
      clip.currentTime = 0;
    }
    clip = article.querySelector(".view:not([hidden]) video");
    vibe.hidden = !step.dataset.mode;
    if (!vibe.hidden) {
      vibe.classList.toggle("end-docked", step.dataset.mode === "end" && vibe.dataset.mode === "menu");
      vibe.dataset.mode = step.dataset.mode;
      orb.ariaExpanded = String(step.dataset.mode === "menu");
    }
    if (previous.contains(focused) && !focused.checkVisibility({ visibilityProperty: true })) play.focus({ preventScroll: true });
    progress();
    sync();
  }

  function jump(index) {
    if (!tour.classList.contains("paused")) playing = !reduced.matches;
    const target = chapters[(index + chapters.length) % chapters.length];
    show(target.querySelector(".steps button"));
  }

  function toggle() {
    playing = !playing;
    tour.classList.toggle("paused", !playing);
    sync();
  }

  // A selected scene stays open for interaction until Play resumes the script.
  function inspect(step) {
    playing = false;
    tour.classList.remove("paused");
    if (step) show(step);
    else sync();
  }

  pills.forEach((pill, i) => pill.onclick = () => jump(i));
  steps.forEach(step => step.onclick = () => {
    if (!step.hasAttribute("data-demo")) return inspect(step);
    playing = !reduced.matches;
    tour.classList.remove("paused");
    show(step);
  });
  play.onclick = toggle;
  tour.querySelector("[data-prev]").onclick = () => jump(chapter - 1);
  tour.querySelector("[data-next]").onclick = () => jump(chapter + 1);
  tour.onkeydown = event => {
    if (event.altKey || event.metaKey || event.ctrlKey || event.target.matches("input, select")) return;
    if (event.key === " " && event.repeat) return;
    if (event.key === "ArrowLeft") jump(chapter - 1);
    else if (event.key === "ArrowRight") jump(chapter + 1);
    else if (event.key === " " && !event.target.closest(".stage button")) toggle();
    else if (event.key === "Escape" && !vibe.hidden && vibe.dataset.mode === "menu") {
      mode("dock");
      orb.focus();
    } else return;
    event.preventDefault();
  };

  function mode(name) {
    inspect(vibe.closest(".chapter").querySelector(`.steps [data-mode="${name}"]`));
  }
  for (const button of vibe.querySelectorAll("[data-vibe]")) {
    button.onclick = () => {
      mode(button.dataset.vibe);
      if (button.dataset.vibe === "dock") orb.focus({ preventScroll: true });
    };
  }
  orb.oncontextmenu = event => {
    event.preventDefault();
    mode("menu");
    vibe.querySelector(".orb-menu button").focus({ preventScroll: true });
  };
  sound.onclick = () => {
    const on = sound.ariaPressed !== "true";
    sound.ariaPressed = String(on);
    sound.textContent = on ? "Sound on" : "Sound off";
    if (on && vibe.dataset.mode === "end") mode("full");
    else if (on && tour.classList.contains("paused")) inspect();
    else updateSound();
  };

  for (const input of tour.querySelectorAll(".limits input")) {
    const update = () => input.nextElementSibling.value = input.value + (input.max === "100" ? "%" : " GB");
    input.oninput = update;
    update();
  }
  tour.querySelectorAll(".limits, .desktop, .meters, .database").forEach(view => {
    view.addEventListener("focusin", () => inspect());
    view.addEventListener("pointerdown", () => inspect());
  });
  for (const button of tour.querySelectorAll("[data-agent], [data-takeover]")) {
    button.onclick = () => {
      const on = button.ariaPressed !== "true";
      button.ariaPressed = String(on);
      button.textContent = button.hasAttribute("data-agent")
        ? (on ? "Agent / Nova" : "Project / Store")
        : (on ? "Hand back" : "Take control");
    };
  }
  tour.querySelector("[data-compact]").onclick = event => {
    const button = event.currentTarget;
    const panel = button.closest(".panel");
    const compact = panel.classList.toggle("compacted");
    const [size, free] = panel.querySelectorAll("p span");
    size.textContent = compact ? "512 MiB" : "640 MiB";
    free.textContent = compact ? "0 MiB" : "128 MiB";
    button.textContent = compact ? "128 MiB reclaimed · Reset" : "Preview compaction";
  };

  link.hidden = tour.hidden = false;
  link.onclick = () => {
    playing = !reduced.matches;
    tour.classList.remove("paused");
    jump(0);
    tour.focus({ preventScroll: true });
  };
  reduced.addEventListener("change", () => {
    if (reduced.matches && playing) toggle();
  });
  document.addEventListener("visibilitychange", sync);
  new IntersectionObserver(([entry]) => {
    visible = entry.isIntersecting;
    sync();
  }).observe(tour.querySelector(".player"));
  jump(0);
})();
