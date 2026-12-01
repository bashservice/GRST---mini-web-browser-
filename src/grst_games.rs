/// Własny moduł retro gier kieszonkowych (100% MIT, zero zależności):
/// - Snake
/// - Tetris
/// - Wyścigi samochodowe (3 pasy, sterowanie strzałkami / WASD jak na małym padzie)
/// - Sokoban, mini Pac-Man, Kółko i krzyżyk
/// - Hard Truck PRL/90 (osobny moduł `grst_truck.rs`)
use crate::grst_gfx::{Canvas, Rect};
use crate::grst_truck::HardTruckGame;
use crate::grst_x11::{XK_DOWN, XK_LEFT, XK_RETURN, XK_RIGHT, XK_UP};
use std::collections::VecDeque;

#[derive(Copy, Clone, Debug, PartialEq)]
pub enum GameId {
    Snake,
    Tetris,
    Racing,
    Sokoban,
    Pacman,
    TicTacToe,
    HardTruck,
}

#[derive(Copy, Clone, PartialEq)]
enum Dir {
    Up,
    Down,
    Left,
    Right,
}

struct SnakeGame {
    cols: i32,
    rows: i32,
    snake: VecDeque<(i32, i32)>,
    dir: Dir,
    pending_dir: Dir,
    food: (i32, i32),
    score: u32,
    game_over: bool,
    rng_state: u64,
}

impl SnakeGame {
    fn new() -> Self {
        let mut g = Self {
            cols: 28,
            rows: 16,
            snake: VecDeque::new(),
            dir: Dir::Right,
            pending_dir: Dir::Right,
            food: (18, 8),
            score: 0,
            game_over: false,
            rng_state: 0x9000_1996_u64,
        };
        g.reset();
        g
    }

    fn next_u32(&mut self) -> u32 {
        self.rng_state = self
            .rng_state
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (self.rng_state >> 32) as u32
    }

    fn reset(&mut self) {
        self.snake.clear();
        self.snake.push_back((8, 8));
        self.snake.push_back((7, 8));
        self.snake.push_back((6, 8));
        self.dir = Dir::Right;
        self.pending_dir = Dir::Right;
        self.score = 0;
        self.game_over = false;
        self.spawn_food();
    }

    fn spawn_food(&mut self) {
        for _ in 0..200 {
            let fx = (self.next_u32() % self.cols as u32) as i32;
            let fy = (self.next_u32() % self.rows as u32) as i32;
            if !self.snake.iter().any(|&p| p == (fx, fy)) {
                self.food = (fx, fy);
                return;
            }
        }
        self.food = (2, 2);
    }

    fn set_dir(&mut self, d: Dir) {
        let opposite = matches!(
            (self.dir, d),
            (Dir::Up, Dir::Down)
                | (Dir::Down, Dir::Up)
                | (Dir::Left, Dir::Right)
                | (Dir::Right, Dir::Left)
        );
        if !opposite {
            self.pending_dir = d;
        }
    }

    fn tick(&mut self) {
        if self.game_over {
            return;
        }
        self.dir = self.pending_dir;
        let (hx, hy) = *self.snake.front().unwrap_or(&(8, 8));
        let (nx, ny) = match self.dir {
            Dir::Up => (hx, hy - 1),
            Dir::Down => (hx, hy + 1),
            Dir::Left => (hx - 1, hy),
            Dir::Right => (hx + 1, hy),
        };

        if nx < 0 || ny < 0 || nx >= self.cols || ny >= self.rows {
            self.game_over = true;
            return;
        }
        if self.snake.iter().any(|&p| p == (nx, ny)) {
            self.game_over = true;
            return;
        }

        self.snake.push_front((nx, ny));
        if (nx, ny) == self.food {
            self.score += 10;
            self.spawn_food();
        } else {
            self.snake.pop_back();
        }
    }

    fn draw(&self, c: &mut Canvas, area: Rect, fg: u32, shade: u32) {
        let cell = 12;
        let board_w = self.cols * cell;
        let board_h = self.rows * cell;
        let bx = area.x + 12;
        let by = area.y + 24;

        c.stroke_rect(
            Rect {
                x: bx - 2,
                y: by - 2,
                w: board_w + 4,
                h: board_h + 4,
            },
            2,
            fg,
        );
        c.draw_text(
            bx,
            area.y + 6,
            &format!("SNAKE  PKT: {}  [STRZALKI/WASD, R=RESTART]", self.score),
            1,
            fg,
        );

        for (idx, &(sx, sy)) in self.snake.iter().enumerate() {
            let color = if idx == 0 { fg } else { shade };
            c.fill_rect(
                Rect {
                    x: bx + sx * cell + 1,
                    y: by + sy * cell + 1,
                    w: cell - 2,
                    h: cell - 2,
                },
                color,
            );
        }

        c.stroke_rect(
            Rect {
                x: bx + self.food.0 * cell + 2,
                y: by + self.food.1 * cell + 2,
                w: cell - 4,
                h: cell - 4,
            },
            2,
            fg,
        );

        if self.game_over {
            c.draw_text(
                bx + 70,
                by + board_h / 2 - 12,
                "GAME OVER! NACISNIJ R",
                2,
                fg,
            );
        }
    }
}

const TETROMINOS: [[[i32; 2]; 4]; 7] = [
    [[0, 1], [1, 1], [2, 1], [3, 1]],
    [[0, 0], [0, 1], [1, 1], [2, 1]],
    [[2, 0], [0, 1], [1, 1], [2, 1]],
    [[1, 0], [2, 0], [1, 1], [2, 1]],
    [[1, 0], [2, 0], [0, 1], [1, 1]],
    [[1, 0], [0, 1], [1, 1], [2, 1]],
    [[0, 0], [1, 0], [1, 1], [2, 1]],
];

struct TetrisGame {
    cols: usize,
    rows: usize,
    grid: Vec<bool>,
    piece: usize,
    rot: u8,
    px: i32,
    py: i32,
    score: u32,
    lines: u32,
    fall_counter: u32,
    game_over: bool,
    rng_state: u64,
}

impl TetrisGame {
    fn new() -> Self {
        let mut g = Self {
            cols: 10,
            rows: 20,
            grid: vec![false; 10 * 20],
            piece: 0,
            rot: 0,
            px: 3,
            py: 0,
            score: 0,
            lines: 0,
            fall_counter: 0,
            game_over: false,
            rng_state: 0xBEEF_1998_u64,
        };
        g.reset();
        g
    }

    fn next_u32(&mut self) -> u32 {
        self.rng_state = self
            .rng_state
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (self.rng_state >> 32) as u32
    }

    fn reset(&mut self) {
        self.grid.fill(false);
        self.score = 0;
        self.lines = 0;
        self.fall_counter = 0;
        self.game_over = false;
        self.spawn_piece();
    }

    fn rotate_cell([x, y]: [i32; 2], rot: u8) -> (i32, i32) {
        match rot % 4 {
            0 => (x, y),
            1 => (3 - y, x),
            2 => (3 - x, 3 - y),
            _ => (y, 3 - x),
        }
    }

    fn collides(&self, piece: usize, rot: u8, nx: i32, ny: i32) -> bool {
        for &cell in &TETROMINOS[piece] {
            let (rx, ry) = Self::rotate_cell(cell, rot);
            let gx = nx + rx;
            let gy = ny + ry;
            if gx < 0 || gx >= self.cols as i32 || gy >= self.rows as i32 {
                return true;
            }
            if gy >= 0 && self.grid[gy as usize * self.cols + gx as usize] {
                return true;
            }
        }
        false
    }

    fn spawn_piece(&mut self) {
        self.piece = (self.next_u32() as usize) % TETROMINOS.len();
        self.rot = 0;
        self.px = 3;
        self.py = 0;
        if self.collides(self.piece, self.rot, self.px, self.py) {
            self.game_over = true;
        }
    }

    fn lock_and_clear(&mut self) {
        for &cell in &TETROMINOS[self.piece] {
            let (rx, ry) = Self::rotate_cell(cell, self.rot);
            let gx = self.px + rx;
            let gy = self.py + ry;
            if gx >= 0 && gx < self.cols as i32 && gy >= 0 && gy < self.rows as i32 {
                self.grid[gy as usize * self.cols + gx as usize] = true;
            }
        }

        let mut cleared = 0u32;
        let mut r = self.rows as i32 - 1;
        while r >= 0 {
            let row_u = r as usize;
            let full = (0..self.cols).all(|c| self.grid[row_u * self.cols + c]);
            if full {
                for y in (1..=row_u).rev() {
                    for c in 0..self.cols {
                        self.grid[y * self.cols + c] = self.grid[(y - 1) * self.cols + c];
                    }
                }
                for c in 0..self.cols {
                    self.grid[c] = false;
                }
                cleared += 1;
            } else {
                r -= 1;
            }
        }

        if cleared > 0 {
            self.lines += cleared;
            self.score += cleared * cleared * 100;
        } else {
            self.score += 10;
        }
        self.spawn_piece();
    }

    fn move_x(&mut self, dx: i32) {
        if !self.game_over && !self.collides(self.piece, self.rot, self.px + dx, self.py) {
            self.px += dx;
        }
    }

    fn rotate(&mut self) {
        if self.game_over {
            return;
        }
        let next_rot = (self.rot + 1) % 4;
        if !self.collides(self.piece, next_rot, self.px, self.py) {
            self.rot = next_rot;
        }
    }

    fn step_down(&mut self) {
        if self.game_over {
            return;
        }
        if !self.collides(self.piece, self.rot, self.px, self.py + 1) {
            self.py += 1;
        } else {
            self.lock_and_clear();
        }
    }

    fn tick(&mut self) {
        if self.game_over {
            return;
        }
        let level = self.lines / 5;
        let fall_divider = 4u32.saturating_sub(level).max(2);
        self.fall_counter += 1;
        if self.fall_counter < fall_divider {
            return;
        }
        self.fall_counter = 0;
        self.step_down();
    }

    fn draw(&self, c: &mut Canvas, area: Rect, fg: u32, shade: u32) {
        let cell = 11;
        let bx = area.x + 20;
        let by = area.y + 24;
        let bw = self.cols as i32 * cell;
        let bh = self.rows as i32 * cell;

        c.stroke_rect(
            Rect {
                x: bx - 2,
                y: by - 2,
                w: bw + 4,
                h: bh + 4,
            },
            2,
            fg,
        );

        for r in 0..self.rows {
            for col in 0..self.cols {
                if self.grid[r * self.cols + col] {
                    c.fill_rect(
                        Rect {
                            x: bx + col as i32 * cell + 1,
                            y: by + r as i32 * cell + 1,
                            w: cell - 2,
                            h: cell - 2,
                        },
                        shade,
                    );
                    c.stroke_rect(
                        Rect {
                            x: bx + col as i32 * cell + 1,
                            y: by + r as i32 * cell + 1,
                            w: cell - 2,
                            h: cell - 2,
                        },
                        1,
                        fg,
                    );
                }
            }
        }

        if !self.game_over {
            for &cell_pt in &TETROMINOS[self.piece] {
                let (rx, ry) = Self::rotate_cell(cell_pt, self.rot);
                let gx = self.px + rx;
                let gy = self.py + ry;
                if gy >= 0 {
                    c.fill_rect(
                        Rect {
                            x: bx + gx * cell + 1,
                            y: by + gy * cell + 1,
                            w: cell - 2,
                            h: cell - 2,
                        },
                        fg,
                    );
                }
            }
        }

        let info_x = bx + bw + 24;
        c.draw_text(info_x, by + 6, "TETRIS RETRO", 2, fg);
        c.draw_text(info_x, by + 34, &format!("WYNIK: {}", self.score), 1, fg);
        c.draw_text(info_x, by + 50, &format!("LINIE: {}", self.lines), 1, fg);
        c.draw_text(info_x, by + 80, "LEWO/PRAWO : RUCH", 1, fg);
        c.draw_text(info_x, by + 94, "GORA / W   : OBROT", 1, fg);
        c.draw_text(info_x, by + 108, "DOL / S    : SPADEK", 1, fg);
        c.draw_text(info_x, by + 122, "R          : RESTART", 1, fg);

        if self.game_over {
            c.draw_text(info_x, by + 148, "KONIEC GRY! [R]", 1, fg);
        }
    }
}

struct RacingGame {
    lanes: i32,
    player_lane: i32,
    player_row: i32,
    obstacles: Vec<(i32, i32)>,
    max_y: i32,
    score: u32,
    speed_divider: u32,
    step_counter: u32,
    road_mark_offset: i32,
    rows_since_spawn: i32,
    game_over: bool,
    rng_state: u64,
}

impl RacingGame {
    fn new() -> Self {
        let mut g = Self {
            lanes: 3,
            player_lane: 1,
            player_row: 14,
            obstacles: Vec::new(),
            max_y: 15,
            score: 0,
            speed_divider: 3,
            step_counter: 0,
            road_mark_offset: 0,
            rows_since_spawn: 5,
            game_over: false,
            rng_state: 0xC0DE_1997_u64,
        };
        g.reset();
        g
    }

    fn next_u32(&mut self) -> u32 {
        self.rng_state = self
            .rng_state
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (self.rng_state >> 32) as u32
    }

    fn reset(&mut self) {
        self.player_lane = 1;
        self.player_row = self.max_y - 1;
        self.obstacles.clear();
        self.score = 0;
        self.speed_divider = 3;
        self.step_counter = 0;
        self.road_mark_offset = 0;
        self.rows_since_spawn = 5;
        self.game_over = false;
    }

    fn move_lane(&mut self, delta: i32) {
        if !self.game_over {
            self.player_lane = (self.player_lane + delta).clamp(0, self.lanes - 1);
        }
    }

    fn move_row(&mut self, delta: i32) {
        if !self.game_over {
            self.player_row = (self.player_row + delta).clamp(0, self.max_y);
        }
    }

    fn tick(&mut self) {
        if self.game_over {
            return;
        }
        self.step_counter += 1;
        if self.step_counter % self.speed_divider != 0 {
            return;
        }
        for obs in &mut self.obstacles {
            obs.1 += 1;
        }
        self.road_mark_offset = (self.road_mark_offset + 4) % 24;
        if self
            .obstacles
            .iter()
            .any(|&(lane, y)| lane == self.player_lane && y == self.player_row)
        {
            self.game_over = true;
            return;
        }
        self.obstacles.retain(|&(_, y)| y <= self.max_y);
        self.score += 5;
        if self.score % 250 == 0 && self.speed_divider > 2 {
            self.speed_divider -= 1;
        }
        self.rows_since_spawn += 1;
        if self.rows_since_spawn >= 5 {
            let mut free_lanes = Vec::new();
            for lane in 0..self.lanes {
                if !self
                    .obstacles
                    .iter()
                    .any(|&(other, y)| other == lane && y < 6)
                {
                    free_lanes.push(lane);
                }
            }
            if free_lanes.len() >= 2 && self.next_u32() % 10 < 7 {
                let lane = free_lanes[(self.next_u32() as usize) % free_lanes.len()];
                self.obstacles.push((lane, 0));
                self.rows_since_spawn = 0;
            }
        }
    }

    fn draw_top_down_car(
        c: &mut Canvas,
        lane_x: i32,
        lane_w: i32,
        car_y: i32,
        car_h: i32,
        body: u32,
        wheel: u32,
    ) {
        let wheel_w = 2;
        let wheel_h = 4;
        let body_w = 10;
        let car_x = lane_x + (lane_w - (body_w + wheel_w * 2 + 2)) / 2;
        let body_x = car_x + wheel_w + 1;
        let right_x = body_x + body_w + 1;
        let body_y = car_y + 1;
        let body_h = (car_h - 2).max(14);
        for x in [car_x, right_x] {
            c.fill_rect(
                Rect {
                    x,
                    y: body_y + 3,
                    w: wheel_w,
                    h: wheel_h,
                },
                wheel,
            );
            c.fill_rect(
                Rect {
                    x,
                    y: body_y + body_h - 7,
                    w: wheel_w,
                    h: wheel_h,
                },
                wheel,
            );
        }
        c.fill_rect(
            Rect {
                x: body_x,
                y: body_y,
                w: body_w,
                h: body_h,
            },
            body,
        );
        c.stroke_rect(
            Rect {
                x: body_x + 2,
                y: body_y + 4,
                w: body_w - 4,
                h: body_h - 8,
            },
            1,
            wheel,
        );
    }

    fn draw(&self, c: &mut Canvas, area: Rect, fg: u32, shade: u32) {
        let lane_w = 34;
        let cell_h = 12;
        let road_x = area.x + 24;
        let road_y = area.y + 22;
        let road_w = self.lanes * lane_w;
        let road_h = (self.max_y + 1) * cell_h;
        c.stroke_rect(
            Rect {
                x: road_x - 3,
                y: road_y - 2,
                w: road_w + 6,
                h: road_h + 4,
            },
            2,
            fg,
        );
        for lane in 1..self.lanes {
            let lx = road_x + lane * lane_w;
            let dash_period = cell_h * 2;
            let mut dash_y = -self.road_mark_offset;
            while dash_y < road_h {
                c.fill_rect(
                    Rect {
                        x: lx - 1,
                        y: road_y + dash_y + 2,
                        w: 2,
                        h: cell_h - 4,
                    },
                    shade,
                );
                dash_y += dash_period;
            }
        }
        for &(lane, y) in &self.obstacles {
            Self::draw_top_down_car(
                c,
                road_x + lane * lane_w,
                lane_w,
                road_y + y * cell_h,
                cell_h * 2,
                shade,
                fg,
            );
        }
        Self::draw_top_down_car(
            c,
            road_x + self.player_lane * lane_w,
            lane_w,
            road_y + self.player_row * cell_h,
            cell_h * 2,
            fg,
            fg,
        );
        let info_x = road_x + road_w + 24;
        c.draw_text(info_x, road_y + 8, "WYSCIGI PAD", 2, fg);
        c.draw_text(
            info_x,
            road_y + 38,
            &format!("DYSTANS: {}", self.score),
            1,
            fg,
        );
        c.draw_text(info_x, road_y + 56, "LEWO/PRAWO (A/D) : ZMIANA PASA", 1, fg);
        c.draw_text(
            info_x,
            road_y + 74,
            "GORA/DOL (W/S)   : RUCH PIONOWY",
            1,
            fg,
        );
        c.draw_text(info_x, road_y + 92, "R                : NOWY WYSCIG", 1, fg);
        if self.game_over {
            c.draw_text(info_x, road_y + 104, "KRAKSA / ZDERZENIE! [R]", 2, fg);
        }
    }
}

struct SokobanGame {
    cols: i32,
    rows: i32,
    walls: Vec<bool>,
    goals: Vec<bool>,
    boxes: Vec<(i32, i32)>,
    player: (i32, i32),
    moves: u32,
    game_over: bool,
}

impl SokobanGame {
    const MAP: [&'static str; 7] = [
        "############",
        "#          #",
        "#  .   $   #",
        "#  ####    #",
        "#  $  .    #",
        "#     @    #",
        "############",
    ];

    fn new() -> Self {
        let mut g = Self {
            cols: 12,
            rows: 7,
            walls: vec![false; 84],
            goals: vec![false; 84],
            boxes: Vec::new(),
            player: (1, 1),
            moves: 0,
            game_over: false,
        };
        g.reset();
        g
    }

    fn reset(&mut self) {
        self.walls.fill(false);
        self.goals.fill(false);
        self.boxes.clear();
        self.moves = 0;
        self.game_over = false;
        for (y, line) in Self::MAP.iter().enumerate() {
            for (x, ch) in line.chars().enumerate() {
                let i = y * self.cols as usize + x;
                match ch {
                    '#' => self.walls[i] = true,
                    '.' => self.goals[i] = true,
                    '$' => self.boxes.push((x as i32, y as i32)),
                    '@' => self.player = (x as i32, y as i32),
                    '*' => {
                        self.goals[i] = true;
                        self.boxes.push((x as i32, y as i32));
                    }
                    '+' => {
                        self.goals[i] = true;
                        self.player = (x as i32, y as i32);
                    }
                    _ => {}
                }
            }
        }
    }

    fn wall(&self, x: i32, y: i32) -> bool {
        x < 0
            || y < 0
            || x >= self.cols
            || y >= self.rows
            || self.walls[y as usize * self.cols as usize + x as usize]
    }

    fn box_at(&self, x: i32, y: i32) -> Option<usize> {
        self.boxes.iter().position(|&(bx, by)| bx == x && by == y)
    }

    fn move_player(&mut self, dx: i32, dy: i32) {
        if self.game_over {
            return;
        }
        let nx = self.player.0 + dx;
        let ny = self.player.1 + dy;
        if self.wall(nx, ny) {
            return;
        }
        if let Some(i) = self.box_at(nx, ny) {
            let bx = nx + dx;
            let by = ny + dy;
            if self.wall(bx, by) || self.box_at(bx, by).is_some() {
                return;
            }
            self.boxes[i] = (bx, by);
        }
        self.player = (nx, ny);
        self.moves += 1;
        self.game_over = self
            .boxes
            .iter()
            .all(|&(x, y)| self.goals[y as usize * self.cols as usize + x as usize]);
    }

    fn draw(&self, c: &mut Canvas, area: Rect, fg: u32, shade: u32) {
        let cell = 16;
        let bx = area.x + 28;
        let by = area.y + 30;
        c.stroke_rect(
            Rect {
                x: bx - 2,
                y: by - 2,
                w: self.cols * cell + 4,
                h: self.rows * cell + 4,
            },
            2,
            fg,
        );
        for y in 0..self.rows {
            for x in 0..self.cols {
                let i = y as usize * self.cols as usize + x as usize;
                let rx = bx + x * cell;
                let ry = by + y * cell;
                if self.walls[i] {
                    c.fill_rect(
                        Rect {
                            x: rx + 1,
                            y: ry + 1,
                            w: cell - 2,
                            h: cell - 2,
                        },
                        shade,
                    );
                } else if self.goals[i] {
                    c.stroke_rect(
                        Rect {
                            x: rx + 4,
                            y: ry + 4,
                            w: cell - 8,
                            h: cell - 8,
                        },
                        2,
                        fg,
                    );
                }
            }
        }
        for &(x, y) in &self.boxes {
            let on_goal = self.goals[y as usize * self.cols as usize + x as usize];
            c.fill_rect(
                Rect {
                    x: bx + x * cell + 2,
                    y: by + y * cell + 2,
                    w: cell - 4,
                    h: cell - 4,
                },
                if on_goal { fg } else { shade },
            );
            c.stroke_rect(
                Rect {
                    x: bx + x * cell + 4,
                    y: by + y * cell + 4,
                    w: cell - 8,
                    h: cell - 8,
                },
                1,
                fg,
            );
        }
        c.fill_rect(
            Rect {
                x: bx + self.player.0 * cell + 4,
                y: by + self.player.1 * cell + 4,
                w: cell - 8,
                h: cell - 8,
            },
            fg,
        );
        let info_x = bx + self.cols * cell + 24;
        c.draw_text(info_x, by, "SOKOBAN", 2, fg);
        c.draw_text(info_x, by + 30, &format!("RUCHY: {}", self.moves), 1, fg);
        c.draw_text(info_x, by + 58, "STRZALKI/WASD: RUCH", 1, fg);
        c.draw_text(info_x, by + 72, "R: RESTART", 1, fg);
        if self.game_over {
            c.draw_text(info_x, by + 100, "WYKONANE! [R]", 2, fg);
        }
    }
}

struct PacmanGame {
    cols: i32,
    rows: i32,
    walls: Vec<bool>,
    dots: Vec<bool>,
    power_dots: Vec<bool>,
    player: (i32, i32),
    player_start: (i32, i32),
    dir: Dir,
    pending_dir: Dir,
    ghosts: Vec<(i32, i32)>,
    lives: u8,
    level: u32,
    score: u32,
    tick_counter: u32,
    power_ticks: u16,
    bonus_pos: Option<(i32, i32)>,
    bonus_ticks: u8,
    next_bonus_tick: u32,
    game_over: bool,
    rng_state: u64,
}

impl PacmanGame {
    const MAPS: [[&'static str; 15]; 2] = [
        [
            "#####################",
            "#.........#.........#",
            "#.###.###.#.###.###.#",
            "#.#.....#...#.....#.#",
            "#.#.###.###.###.#.#.#",
            "#...................#",
            "###.###.#.#.###.###.#",
            "#...#...#.#...#...#.#",
            "#.#.#.###.###.#.#.#.#",
            "#.#.#.........#.#.#.#",
            "#.#.###.###.###.#.#.#",
            "#...................#",
            "#.###.#.....#.###.#.#",
            "#.....#..@..#.....#.#",
            "#####################",
        ],
        [
            "#####################",
            "#.........#.........#",
            "#.###.###.#.###.###.#",
            "#.#.....#...#.....#.#",
            "#.#.###.###.###.#.#.#",
            "#...................#",
            "###.###.#.#.###.###.#",
            "#...#.....#.....#...#",
            "#.#.#.###.#.###.#.#.#",
            "#.#...#.......#...#.#",
            "#.#.###.###.###.#.#.#",
            "#...................#",
            "#.###.#.....#.###.#.#",
            "#.....#..@..#.....#.#",
            "#####################",
        ],
    ];
    const POWER_POSITIONS: [(i32, i32); 4] = [(1, 1), (19, 1), (1, 13), (17, 13)];
    const GHOST_STARTS: [(i32, i32); 2] = [(10, 9), (10, 11)];
    const POWER_DURATION: u16 = 60;
    const BONUS_INTERVAL: u32 = 150;
    const BONUS_DURATION: u8 = 31;

    fn new() -> Self {
        let mut g = Self {
            cols: 21,
            rows: 15,
            walls: vec![false; 315],
            dots: vec![false; 315],
            power_dots: vec![false; 315],
            player: (10, 13),
            player_start: (10, 13),
            dir: Dir::Left,
            pending_dir: Dir::Left,
            ghosts: Self::GHOST_STARTS.to_vec(),
            lives: 3,
            level: 1,
            score: 0,
            tick_counter: 0,
            power_ticks: 0,
            bonus_pos: None,
            bonus_ticks: 0,
            next_bonus_tick: Self::BONUS_INTERVAL,
            game_over: false,
            rng_state: 0xCAFE_BABE_u64,
        };
        g.reset();
        g
    }

    fn reset(&mut self) {
        self.level = 1;
        self.lives = 3;
        self.score = 0;
        self.tick_counter = 0;
        self.power_ticks = 0;
        self.bonus_pos = None;
        self.bonus_ticks = 0;
        self.next_bonus_tick = Self::BONUS_INTERVAL;
        self.game_over = false;
        self.load_maze();
    }

    fn load_maze(&mut self) {
        self.walls.fill(false);
        self.dots.fill(false);
        self.power_dots.fill(false);
        self.ghosts = Self::GHOST_STARTS.to_vec();
        self.dir = Dir::Left;
        self.pending_dir = Dir::Left;
        let map = &Self::MAPS[(self.level as usize - 1) % Self::MAPS.len()];
        for (y, line) in map.iter().enumerate() {
            for (x, ch) in line.chars().enumerate() {
                let i = y * self.cols as usize + x;
                if ch == '#' {
                    self.walls[i] = true;
                } else if ch == '@' {
                    self.player_start = (x as i32, y as i32);
                } else if Self::POWER_POSITIONS.contains(&(x as i32, y as i32)) {
                    self.power_dots[i] = true;
                } else {
                    self.dots[i] = true;
                }
            }
        }
        self.player = self.player_start;
        self.power_ticks = 0;
        self.bonus_pos = None;
        self.bonus_ticks = 0;
    }

    fn next_u32(&mut self) -> u32 {
        self.rng_state = self
            .rng_state
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (self.rng_state >> 32) as u32
    }

    fn set_dir(&mut self, d: Dir) {
        self.pending_dir = d;
    }

    fn blocked(&self, x: i32, y: i32) -> bool {
        x < 0
            || y < 0
            || x >= self.cols
            || y >= self.rows
            || self.walls[y as usize * self.cols as usize + x as usize]
    }

    fn collect_items(&mut self) {
        let index = self.player.1 as usize * self.cols as usize + self.player.0 as usize;
        if self.dots[index] {
            self.dots[index] = false;
            self.score += 10;
        }
        if self.power_dots[index] {
            self.power_dots[index] = false;
            self.power_ticks = Self::POWER_DURATION;
            self.score += 50;
        }
        if self.bonus_pos == Some(self.player) && self.bonus_ticks > 0 {
            self.bonus_pos = None;
            self.bonus_ticks = 0;
            self.lives = self.lives.saturating_add(1);
            self.score += 100;
        }
    }

    fn lose_life(&mut self) {
        self.lives = self.lives.saturating_sub(1);
        self.power_ticks = 0;
        self.player = self.player_start;
        self.ghosts = Self::GHOST_STARTS.to_vec();
        if self.lives == 0 {
            self.game_over = true;
        }
    }

    fn resolve_collisions(&mut self) {
        for index in 0..self.ghosts.len() {
            if self.ghosts[index] != self.player {
                continue;
            }
            if self.power_ticks > 0 {
                self.score += 200;
                self.ghosts[index] = Self::GHOST_STARTS[index % Self::GHOST_STARTS.len()];
            } else {
                self.lose_life();
                return;
            }
        }
    }

    fn distances_from_player(&self) -> Vec<u16> {
        let mut distances = vec![u16::MAX; (self.cols * self.rows) as usize];
        let start = self.player.1 as usize * self.cols as usize + self.player.0 as usize;
        let mut queue = VecDeque::from([self.player]);
        distances[start] = 0;
        let directions = [(0, -1), (0, 1), (-1, 0), (1, 0)];
        while let Some((x, y)) = queue.pop_front() {
            let current = distances[y as usize * self.cols as usize + x as usize];
            for (dx, dy) in directions {
                let nx = x + dx;
                let ny = y + dy;
                if self.blocked(nx, ny) {
                    continue;
                }
                let next_index = ny as usize * self.cols as usize + nx as usize;
                if distances[next_index] == u16::MAX {
                    distances[next_index] = current.saturating_add(1);
                    queue.push_back((nx, ny));
                }
            }
        }
        distances
    }

    fn move_ghosts(&mut self) {
        let distances = self.distances_from_player();
        let directions = [(0, -1), (0, 1), (-1, 0), (1, 0)];
        for index in 0..self.ghosts.len() {
            let (gx, gy) = self.ghosts[index];
            let options: Vec<(u16, (i32, i32))> = directions
                .iter()
                .filter_map(|&(dx, dy)| {
                    let nx = gx + dx;
                    let ny = gy + dy;
                    if self.blocked(nx, ny) {
                        None
                    } else {
                        let distance = distances[ny as usize * self.cols as usize + nx as usize];
                        Some((distance, (nx, ny)))
                    }
                })
                .collect();
            if options.is_empty() {
                continue;
            }
            let target_distance = if self.power_ticks > 0 {
                options
                    .iter()
                    .map(|(distance, _)| *distance)
                    .max()
                    .unwrap_or(0)
            } else {
                options
                    .iter()
                    .map(|(distance, _)| *distance)
                    .min()
                    .unwrap_or(0)
            };
            let best: Vec<(i32, i32)> = options
                .iter()
                .filter(|(distance, _)| *distance == target_distance)
                .map(|(_, position)| *position)
                .collect();
            let pick = self.next_u32() as usize % best.len();
            self.ghosts[index] = best[pick];
        }
    }

    fn spawn_life_bonus(&mut self) {
        let mut candidates = Vec::new();
        for y in 1..self.rows - 1 {
            for x in 1..self.cols - 1 {
                let position = (x, y);
                if !self.blocked(x, y)
                    && position != self.player
                    && !self.ghosts.contains(&position)
                {
                    candidates.push(position);
                }
            }
        }
        if !candidates.is_empty() {
            let index = self.next_u32() as usize % candidates.len();
            self.bonus_pos = Some(candidates[index]);
            self.bonus_ticks = Self::BONUS_DURATION;
        }
        self.next_bonus_tick = self.tick_counter.saturating_add(Self::BONUS_INTERVAL);
    }

    fn advance_level(&mut self) {
        self.level = self.level.saturating_add(1);
        self.load_maze();
    }

    fn tick(&mut self) {
        if self.game_over {
            return;
        }
        let (dx, dy) = match self.pending_dir {
            Dir::Up => (0, -1),
            Dir::Down => (0, 1),
            Dir::Left => (-1, 0),
            Dir::Right => (1, 0),
        };
        if !self.blocked(self.player.0 + dx, self.player.1 + dy) {
            self.dir = self.pending_dir;
        }
        let (dx, dy) = match self.dir {
            Dir::Up => (0, -1),
            Dir::Down => (0, 1),
            Dir::Left => (-1, 0),
            Dir::Right => (1, 0),
        };
        let nx = self.player.0 + dx;
        let ny = self.player.1 + dy;
        if !self.blocked(nx, ny) {
            self.player = (nx, ny);
        }
        self.collect_items();
        self.tick_counter = self.tick_counter.wrapping_add(1);
        if self.tick_counter % 3 == 0 {
            self.move_ghosts();
        }
        self.resolve_collisions();
        if self.game_over {
            return;
        }
        if self.power_ticks > 0 {
            self.power_ticks -= 1;
        }
        if self.bonus_ticks > 0 {
            self.bonus_ticks -= 1;
            if self.bonus_ticks == 0 {
                self.bonus_pos = None;
            }
        }
        if self.bonus_pos.is_none() && self.tick_counter >= self.next_bonus_tick {
            self.spawn_life_bonus();
        }
        if !self.dots.iter().any(|&dot| dot) && !self.power_dots.iter().any(|&dot| dot) {
            self.advance_level();
        }
    }

    fn draw(&self, c: &mut Canvas, area: Rect, fg: u32, shade: u32) {
        let cell = 12;
        let bx = area.x + 18;
        let by = area.y + 24;
        c.stroke_rect(
            Rect {
                x: bx - 2,
                y: by - 2,
                w: self.cols * cell + 4,
                h: self.rows * cell + 4,
            },
            2,
            fg,
        );
        for y in 0..self.rows {
            for x in 0..self.cols {
                let i = y as usize * self.cols as usize + x as usize;
                let rx = bx + x * cell;
                let ry = by + y * cell;
                if self.walls[i] {
                    c.fill_rect(
                        Rect {
                            x: rx + 1,
                            y: ry + 1,
                            w: cell - 2,
                            h: cell - 2,
                        },
                        shade,
                    );
                } else if self.dots[i] {
                    c.fill_rect(
                        Rect {
                            x: rx + cell / 2 - 1,
                            y: ry + cell / 2 - 1,
                            w: 3,
                            h: 3,
                        },
                        fg,
                    );
                } else if self.power_dots[i] && self.tick_counter / 4 % 2 == 0 {
                    c.fill_rect(
                        Rect {
                            x: rx + cell / 2 - 3,
                            y: ry + cell / 2 - 3,
                            w: 7,
                            h: 7,
                        },
                        fg,
                    );
                }
            }
        }
        if let Some((x, y)) = self.bonus_pos {
            if self.bonus_ticks > 0 && self.tick_counter / 3 % 2 == 0 {
                c.fill_rect(
                    Rect {
                        x: bx + x * cell + 2,
                        y: by + y * cell + 2,
                        w: cell - 4,
                        h: cell - 4,
                    },
                    fg,
                );
            }
        }
        c.fill_rect(
            Rect {
                x: bx + self.player.0 * cell + 2,
                y: by + self.player.1 * cell + 2,
                w: cell - 4,
                h: cell - 4,
            },
            fg,
        );
        for &(x, y) in &self.ghosts {
            let rect = Rect {
                x: bx + x * cell + 2,
                y: by + y * cell + 2,
                w: cell - 4,
                h: cell - 4,
            };
            if self.power_ticks > 0 {
                c.fill_rect(rect, shade);
            }
            c.stroke_rect(rect, 2, fg);
        }
        let info_x = bx + self.cols * cell + 18;
        c.draw_text(info_x, by, "PAC-MAN", 2, fg);
        c.draw_text(info_x, by + 30, &format!("PKT: {}", self.score), 1, fg);
        c.draw_text(info_x, by + 48, &format!("ZYCIA: {}", self.lives), 1, fg);
        c.draw_text(info_x, by + 64, &format!("POZIOM: {}", self.level), 1, fg);
        c.draw_text(info_x, by + 80, "STRZALKI/WASD", 1, fg);
        c.draw_text(info_x, by + 96, "R: RESTART", 1, fg);
        if self.power_ticks > 0 {
            c.draw_text(
                info_x,
                by + 112,
                &format!("UCIECZKA: {}s", self.power_ticks as u32 / 8),
                1,
                fg,
            );
        }
        if self.game_over {
            c.draw_text(info_x, by + 132, "KONIEC! [R]", 2, fg);
        }
    }
}

struct TicTacToeGame {
    board: [u8; 9],
    cursor: usize,
    game_over: bool,
    winner: u8,
}

impl TicTacToeGame {
    fn new() -> Self {
        Self {
            board: [0; 9],
            cursor: 4,
            game_over: false,
            winner: 0,
        }
    }

    fn reset(&mut self) {
        self.board = [0; 9];
        self.cursor = 4;
        self.game_over = false;
        self.winner = 0;
    }

    fn board_winner(board: &[u8; 9]) -> u8 {
        const LINES: [[usize; 3]; 8] = [
            [0, 1, 2],
            [3, 4, 5],
            [6, 7, 8],
            [0, 3, 6],
            [1, 4, 7],
            [2, 5, 8],
            [0, 4, 8],
            [2, 4, 6],
        ];
        LINES
            .iter()
            .find_map(|line| {
                let player = board[line[0]];
                (player != 0 && player == board[line[1]] && player == board[line[2]])
                    .then_some(player)
            })
            .unwrap_or(0)
    }

    fn minimax(board: &mut [u8; 9], player: u8) -> i32 {
        match Self::board_winner(board) {
            2 => return 10,
            1 => return -10,
            _ => {}
        }
        if board.iter().all(|&cell| cell != 0) {
            return 0;
        }

        let maximize = player == 2;
        let mut best = if maximize { i32::MIN } else { i32::MAX };
        for index in 0..board.len() {
            if board[index] != 0 {
                continue;
            }
            board[index] = player;
            let score = Self::minimax(board, if maximize { 1 } else { 2 });
            board[index] = 0;
            best = if maximize {
                best.max(score)
            } else {
                best.min(score)
            };
        }
        best
    }

    fn finish_turn(&mut self) {
        self.winner = Self::board_winner(&self.board);
        self.game_over = self.winner != 0 || self.board.iter().all(|&cell| cell != 0);
    }

    fn play(&mut self) {
        if self.game_over || self.board[self.cursor] != 0 {
            return;
        }
        self.board[self.cursor] = 1;
        self.finish_turn();
        if self.game_over {
            return;
        }

        self.computer_turn();
    }

    fn computer_turn(&mut self) {
        if self.game_over {
            return;
        }
        let mut best_score = i32::MIN;
        let mut best_move = None;
        for index in 0..self.board.len() {
            if self.board[index] != 0 {
                continue;
            }
            self.board[index] = 2;
            let score = Self::minimax(&mut self.board, 1);
            self.board[index] = 0;
            if score > best_score {
                best_score = score;
                best_move = Some(index);
            }
        }
        if let Some(index) = best_move {
            self.board[index] = 2;
        }
        self.finish_turn();
    }

    fn handle_key(&mut self, keysym: u64) {
        let (x, y) = ((self.cursor % 3) as i32, (self.cursor / 3) as i32);
        let (dx, dy) = match keysym {
            XK_UP => (0, -1),
            XK_DOWN => (0, 1),
            XK_LEFT => (-1, 0),
            XK_RIGHT => (1, 0),
            XK_RETURN => {
                self.play();
                return;
            }
            _ => return,
        };
        let next_x = (x + dx).clamp(0, 2);
        let next_y = (y + dy).clamp(0, 2);
        self.cursor = next_y as usize * 3 + next_x as usize;
    }

    fn draw(&self, c: &mut Canvas, area: Rect, fg: u32, shade: u32) {
        let board_size = (area.h - 28).clamp(120, 180).min(area.w - 200);
        let cell = board_size / 3;
        let board_x = area.x + 18;
        let board_y = area.y + 18;
        for line in 1..3 {
            c.fill_rect(
                Rect {
                    x: board_x + line * cell - 1,
                    y: board_y,
                    w: 2,
                    h: board_size,
                },
                fg,
            );
            c.fill_rect(
                Rect {
                    x: board_x,
                    y: board_y + line * cell - 1,
                    w: board_size,
                    h: 2,
                },
                fg,
            );
        }
        for (index, &mark) in self.board.iter().enumerate() {
            let x = board_x + (index % 3) as i32 * cell;
            let y = board_y + (index / 3) as i32 * cell;
            if index == self.cursor && !self.game_over {
                c.stroke_rect(
                    Rect {
                        x: x + 3,
                        y: y + 3,
                        w: cell - 6,
                        h: cell - 6,
                    },
                    2,
                    shade,
                );
            }
            if mark != 0 {
                let symbol = if mark == 1 { "X" } else { "O" };
                let text_width = 24;
                c.draw_text(
                    x + (cell - text_width) / 2,
                    y + (cell - 24) / 2,
                    symbol,
                    3,
                    fg,
                );
            }
        }
        let info_x = board_x + board_size + 22;
        c.draw_text(info_x, board_y + 4, "KOLKO I KRZYZYK", 2, fg);
        c.draw_text(info_x, board_y + 42, "TY: X", 1, fg);
        c.draw_text(info_x, board_y + 58, "KOMPUTER: O", 1, fg);
        c.draw_text(info_x, board_y + 88, "STRZALKI + ENTER", 1, fg);
        if self.game_over {
            let result = match self.winner {
                1 => "WYGRANA!",
                2 => "KOMPUTER WYGRAL",
                _ => "REMIS",
            };
            c.draw_text(info_x, board_y + 116, result, 2, fg);
            c.draw_text(info_x, board_y + 142, "R: NOWA GRA", 1, fg);
        }
    }
}

pub struct RetroGamesSuite {
    pub active_game: GameId,
    snake: SnakeGame,
    tetris: TetrisGame,
    racing: RacingGame,
    sokoban: SokobanGame,
    pacman: PacmanGame,
    tic_tac_toe: TicTacToeGame,
    hard_truck: HardTruckGame,
}

impl RetroGamesSuite {
    pub fn new() -> Self {
        Self {
            active_game: GameId::Snake,
            snake: SnakeGame::new(),
            tetris: TetrisGame::new(),
            racing: RacingGame::new(),
            sokoban: SokobanGame::new(),
            pacman: PacmanGame::new(),
            tic_tac_toe: TicTacToeGame::new(),
            hard_truck: HardTruckGame::new(),
        }
    }

    pub fn select_game(&mut self, id: GameId) {
        self.active_game = id;
    }

    pub fn restart_current(&mut self) {
        match self.active_game {
            GameId::Snake => self.snake.reset(),
            GameId::Tetris => self.tetris.reset(),
            GameId::Racing => self.racing.reset(),
            GameId::Sokoban => self.sokoban.reset(),
            GameId::Pacman => self.pacman.reset(),
            GameId::TicTacToe => self.tic_tac_toe.reset(),
            GameId::HardTruck => self.hard_truck.reset(),
        }
    }

    pub fn handle_key(&mut self, keysym: u64, ch: Option<char>) {
        let c_low = ch.map(|c| c.to_ascii_lowercase());
        if c_low == Some('r') {
            self.restart_current();
            return;
        }
        match self.active_game {
            GameId::Snake => match (keysym, c_low) {
                (XK_UP, _) | (_, Some('w')) => self.snake.set_dir(Dir::Up),
                (XK_DOWN, _) | (_, Some('s')) => self.snake.set_dir(Dir::Down),
                (XK_LEFT, _) | (_, Some('a')) => self.snake.set_dir(Dir::Left),
                (XK_RIGHT, _) | (_, Some('d')) => self.snake.set_dir(Dir::Right),
                (XK_RETURN, _) if self.snake.game_over => self.snake.reset(),
                _ => {}
            },
            GameId::Tetris => match (keysym, c_low) {
                (XK_LEFT, _) | (_, Some('a')) => self.tetris.move_x(-1),
                (XK_RIGHT, _) | (_, Some('d')) => self.tetris.move_x(1),
                (XK_UP, _) | (_, Some('w')) => self.tetris.rotate(),
                (XK_DOWN, _) | (_, Some('s')) => self.tetris.step_down(),
                (XK_RETURN, _) if self.tetris.game_over => self.tetris.reset(),
                _ => {}
            },
            GameId::Racing => match (keysym, c_low) {
                (XK_LEFT, _) | (_, Some('a')) => self.racing.move_lane(-1),
                (XK_RIGHT, _) | (_, Some('d')) => self.racing.move_lane(1),
                (XK_UP, _) | (_, Some('w')) => self.racing.move_row(-1),
                (XK_DOWN, _) | (_, Some('s')) => self.racing.move_row(1),
                (XK_RETURN, _) if self.racing.game_over => self.racing.reset(),
                _ => {}
            },
            GameId::Sokoban => match (keysym, c_low) {
                (XK_UP, _) | (_, Some('w')) => self.sokoban.move_player(0, -1),
                (XK_DOWN, _) | (_, Some('s')) => self.sokoban.move_player(0, 1),
                (XK_LEFT, _) | (_, Some('a')) => self.sokoban.move_player(-1, 0),
                (XK_RIGHT, _) | (_, Some('d')) => self.sokoban.move_player(1, 0),
                (XK_RETURN, _) if self.sokoban.game_over => self.sokoban.reset(),
                _ => {}
            },
            GameId::Pacman => match (keysym, c_low) {
                (XK_UP, _) | (_, Some('w')) => self.pacman.set_dir(Dir::Up),
                (XK_DOWN, _) | (_, Some('s')) => self.pacman.set_dir(Dir::Down),
                (XK_LEFT, _) | (_, Some('a')) => self.pacman.set_dir(Dir::Left),
                (XK_RIGHT, _) | (_, Some('d')) => self.pacman.set_dir(Dir::Right),
                (XK_RETURN, _) if self.pacman.game_over => self.pacman.reset(),
                _ => {}
            },
            GameId::TicTacToe => match (keysym, c_low) {
                (XK_UP, _) | (_, Some('w')) => self.tic_tac_toe.handle_key(XK_UP),
                (XK_DOWN, _) | (_, Some('s')) => self.tic_tac_toe.handle_key(XK_DOWN),
                (XK_LEFT, _) | (_, Some('a')) => self.tic_tac_toe.handle_key(XK_LEFT),
                (XK_RIGHT, _) | (_, Some('d')) => self.tic_tac_toe.handle_key(XK_RIGHT),
                (XK_RETURN, _) => self.tic_tac_toe.handle_key(XK_RETURN),
                _ => {}
            },
            GameId::HardTruck => self.hard_truck.handle_key(keysym, ch),
        }
    }

    pub fn tick(&mut self) {
        match self.active_game {
            GameId::Snake => self.snake.tick(),
            GameId::Tetris => self.tetris.tick(),
            GameId::Racing => self.racing.tick(),
            GameId::Sokoban => {}
            GameId::Pacman => self.pacman.tick(),
            GameId::TicTacToe => {}
            GameId::HardTruck => self.hard_truck.tick(),
        }
    }

    pub fn draw(&self, c: &mut Canvas, area: Rect, fg: u32, shade: u32) {
        match self.active_game {
            GameId::Snake => self.snake.draw(c, area, fg, shade),
            GameId::Tetris => self.tetris.draw(c, area, fg, shade),
            GameId::Racing => self.racing.draw(c, area, fg, shade),
            GameId::Sokoban => self.sokoban.draw(c, area, fg, shade),
            GameId::Pacman => self.pacman.draw(c, area, fg, shade),
            GameId::TicTacToe => self.tic_tac_toe.draw(c, area, fg, shade),
            GameId::HardTruck => self.hard_truck.draw(c, area, fg, shade),
        }
    }
}
