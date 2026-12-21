from manim import *

config.background_color = ManimColor('#caf0f8')
config.frame_width = 8
config.frame_height = 8


def px(x, y):
    return np.array([(x - 200) / 50, (200 - y) / 50, 0])


def block(x, y, width, height, color):
    return Rectangle(width=width / 50, height=height / 50, color=ManimColor(color), fill_opacity=1, stroke_width=0).move_to(px(x, y), aligned_edge=UL)


class Task(Scene):
    def construct(self):
        chimney = block(255, 90, 30, 70, '#6d597a')
        roof = Polygon(px(80, 190), px(200, 90), px(320, 190), color=ManimColor('#b56576'), fill_opacity=1, stroke_width=0)
        walls = block(100, 190, 200, 160, '#eaac8b')
        door = block(175, 260, 50, 90, '#6d597a')
        window_l = block(120, 215, 40, 40, '#ffffff')
        window_r = block(240, 215, 40, 40, '#ffffff')
        self.add(chimney, roof, walls, door, window_l, window_r)
