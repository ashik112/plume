function setup() {
  createCanvas(400, 400);
  background(255);
  noFill();

  stroke('#e76f51');
  strokeWeight(6);
  drawingContext.setLineDash([18, 12]);
  circle(200, 200, 280);

  stroke('#264653');
  strokeWeight(4);
  drawingContext.setLineDash([10, 10]);
  line(80, 200, 320, 200);
  line(200, 80, 200, 320);
  noLoop();
}
