function setup() {
  createCanvas(400, 400);
  background('#14213d');
  noStroke();
  fill('#fca311');
  circle(200, 200, 240);
  fill('#14213d');
  circle(250, 165, 220);
  fill(255);
  const stars = [[320, 90], [340, 260], [290, 320], [90, 80], [60, 300]];
  for (const [x, y] of stars) {
    circle(x, y, 10);
  }
  noLoop();
}
