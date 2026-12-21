function setup() {
  createCanvas(400, 400);
  background('#caf0f8');
  noStroke();
  wave(220, 18, 80, 0, '#48cae4');
  wave(270, 14, 60, 1, '#0096c7');
  wave(320, 10, 50, 2, '#023e8a');
  noLoop();
}

function wave(base, amp, period, phase, c) {
  fill(c);
  beginShape();
  vertex(0, 400);
  for (let x = 0; x <= 400; x += 5) {
    vertex(x, base + amp * sin((x / period) * TWO_PI + phase));
  }
  vertex(400, 400);
  endShape(CLOSE);
}
