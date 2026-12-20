(() => {
    "use strict";
    const {loops, endsSeconds} = document.querySelector("main").dataset;
    const limit = BigInt(loops);
    const ends = endsSeconds.split(" ").map(pair => pair.split("/").map(BigInt));
    // One pass and a nanosecond clock reading are both integral in this
    // unit. Compare intermediate boundaries by cross multiplication.
    const [last, unit] = ends[ends.length - 1];
    const scale = 1000000000n * unit;
    const duration = last * 1000000000n;
    const images = document.images;
    const video = document.querySelector("video");
    const controls = document.querySelector("fieldset");
    const status = document.querySelector("[role=status]");
    const toggle = document.getElementById("toggle");
    const seek = document.getElementById("seek");
    const position = document.getElementById("position");
    const milliseconds = ticks => Number(ticks) / Number(unit) / 1e6;
    const clock = () => BigInt(Math.round(performance.now() * 1e6)) * unit;
    seek.max = milliseconds(duration);
    if (ends.every(([n, d]) => n * 1000n % d === 0n)) seek.step = 1;

    let playing = false, current = 0, pass = 1n, time = 0n;
    let origin, timer;
    function display() {
        // At a boundary the next picture is current. Hold the last at EOF.
        let low = 0, high = ends.length - 1;
        while (low < high) {
            const mid = Math.floor((low + high) / 2);
            const [n, d] = ends[mid];
            if (time * d < n * scale) high = mid;
            else low = mid + 1;
        }
        if (!video && low !== current) {
            images[current].hidden = true;
            images[low].hidden = false;
        }
        current = low;
        const text = `Frame ${low + 1} of ${ends.length}, ${milliseconds(time)} of ${seek.max} ms, pass ${pass}` +
            (limit ? ` of ${limit}` : "");
        position.textContent = text;
        seek.value = milliseconds(time);
        seek.setAttribute("aria-valuetext", text);
    }

    function pause(message) {
        playing = false;
        cancelAnimationFrame(timer);
        if (video) video.pause();
        toggle.textContent = "Play";
        status.textContent = message;
        display();
    }

    function finish() {
        time = duration;
        pause("Ended");
    }

    function sync() {
        if (video) {
            time = BigInt(Math.round(video.currentTime * 1e9)) * unit;
            if (time > duration) time = duration;
        } else {
            // Derive both pass and frame from one anchor, even after a
            // suspended tab misses several complete passes.
            const elapsed = clock() - origin;
            if (limit && elapsed >= limit * duration) {
                pass = limit;
                finish();
                return;
            }
            pass = elapsed / duration + 1n;
            time = elapsed % duration;
        }
        display();
    }

    function tick() {
        sync();
        if (playing) timer = requestAnimationFrame(tick);
    }

    function start() {
        cancelAnimationFrame(timer);
        playing = true;
        toggle.textContent = "Pause";
        status.textContent = "Playing";
        if (video) {
            video.play().catch(error => {
                if (playing && video.paused && error.name !== "AbortError")
                    pause("Cannot play this video in this browser.");
            });
        } else {
            origin = clock() - ((pass - 1n) * duration + time);
        }
        timer = requestAnimationFrame(tick);
    }

    function move(to) {
        time = to;
        if (video) video.currentTime = Number(time) / Number(scale);
        display();
    }

    function replay() {
        pass = 1n;
        move(0n);
        start();
    }

    document.getElementById("replay").onclick = replay;
    toggle.onclick = () => {
        if (playing) {
            sync();
            if (playing) pause("Paused");
        } else if (time === duration) replay();
        else start();
    };
    seek.oninput = () => {
        if (!playing && time === duration) pass = 1n;
        const ms = seek.valueAsNumber;
        move(ms >= milliseconds(duration) ? duration : BigInt(Math.round(ms * 1e6)) * unit);
        if (playing && time < duration) start();
        else pause("Paused");
    };

    function ready() {
        controls.disabled = false;
        pause("Paused");
    }

    function fail(message) {
        controls.disabled = true;
        pause(message);
    }

    if (video) {
        video.onended = () => {
            if (!playing || !video.ended) return;
            if (pass === limit) return finish();
            pass++;
            move(0n);
            start();
        };
        video.onerror = () => fail("This browser cannot decode the embedded video.");
        if (video.error) video.onerror();
        else if (video.readyState >= 2) ready();
        else video.onloadeddata = ready;
    } else {
        Promise.all(Array.from(images, (image, i) =>
            image.decode().catch(() => { throw i; })
        )).then(ready, i => fail(`Cannot decode frame ${i + 1}.`));
    }
})();
