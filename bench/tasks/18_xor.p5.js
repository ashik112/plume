function setup() {
  createCanvas(400, 400);
  background(255);
  noStroke();
  fill('#3a0ca3');
  beginShape();
  for (let a = 0; a < TWO_PI; a += 0.02) vertex(160 + 100 * cos(a), 200 + 100 * sin(a));
  beginContour();
  for (let a = TWO_PI; a > 0; a -= 0.02) vertex(240 + 100 * cos(a), 200 + 100 * sin(a));
  endContour();
  endShape(CLOSE);
  noLoop();
}
