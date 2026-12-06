//! The graph view's logic (`graphmodel`, `forcelayout`, `graphsimulation`, `graphgeometry`,
//! `graphframe`): the link graph of the vault as nodes and edges, its force layout and the
//! simulation that runs it, the geometry of the scene-graph renderer's meshes and the label rule,
//! and the camera, frame, hit test and labels every renderer shares. What stays C++ until Phase 9:
//! `GraphItem` (the Qt Quick item: input, painting with the scene graph and with `QPainter`) and
//! `GraphSceneNode` (the scene-graph nodes that hold the meshes).

pub mod forcelayout;
pub mod frame;
pub mod geometry;
pub mod model;
pub mod simulation;
