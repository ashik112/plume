function setup() {
  createCanvas(400, 400);
  noStroke();

  const sky = drawingContext.createLinearGradient(0, 0, 0, 400);
  sky.addColorStop(0, '#ffd6a5');
  sky.addColorStop(1, '#ff7b54');
  drawingContext.fillStyle = sky;
  rect(0, 0, 400, 400);

  const sun = drawingContext.createRadialGradient(200, 250, 0, 200, 250, 70);
  sun.addColorStop(0, '#fff7d6');
  sun.addColorStop(1, '#ffb347');
  drawingContext.fillStyle = sun;
  circle(200, 250, 140);

  hill(290, 25, 1, 0, '#7a5c61');
  hill(330, 20, 2, 1, '#3d2c3e');
  noLoop();
}

function hill(base, amp, waves, phase, c) {
  fill(c);
  beginShape();
  vertex(0, 400);
  for (let x = 0; x <= 400; x += 10) {
    vertex(x, base - amp * sin((x / 400) * waves * TWO_PI + phase));
  }
  vertex(400, 400);
  endShape(CLOSE);
}
