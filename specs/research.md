# Research

Papers and talks that inform the design. Collected on 2026-12-23 from abstracts, publication pages and search excerpts, not full readings. Numbers are the authors' claims on their hardware. Read the source before implementing, and record what was learned in the matching spec.

Priority: A shapes a decision now, B is needed when its milestone starts, C is an option to evaluate.

## CPU, ECS and memory
| P | Work | Use here | Spec |
|---|---|---|---|
| A | [Exploring the Theory and Practice of Concurrency in the ECS Pattern](https://arxiv.org/abs/2508.15264), Redmond et al., OOPSLA 2025 | Defines a class of ECS programs that is deterministic whatever the scheduler does, and finds existing frameworks leave such concurrency unused. Basis for the schedule rules | 005 |
| B | [The Essence of Entity Component System](https://arxiv.org/abs/2606.14919), 2026 preprint | Formal invariants of archetype storage and migration, a source of property tests | 005 |
| A | [Correct and Efficient Work-Stealing for Weak Memory Models](https://research.manchester.ac.uk/en/publications/correct-and-efficient-work-stealing-for-weak-memory-models/), Lê et al., PPoPP 2013 | Deque for ARM and x86. A [later article](https://wingolog.org/archives/2022/10/03/on-correct-and-efficient-work-stealing-for-weak-memory-models) reports a bug in it, so use a tested library instead of our own deque | 005 |
| B | Scheduling Multithreaded Computations by Work Stealing, Blumofe and Leiserson, J. ACM 46(5), 1999 | Time and space bounds of work stealing | 005 |
| C | [Parallelizing the Naughty Dog Engine Using Fibers](https://gdcvault.com/play/1022186), Gyrling, GDC 2015 | Waiting without blocking a worker. Compare with running other jobs while waiting | 005 |
| C | [Mimalloc: Free List Sharding in Action](https://www.microsoft.com/en-us/research/publication/mimalloc-free-list-sharding-in-action), Leijen et al., 2019 | Global allocator candidate for non-frame allocations | 001 |
| B | [Implementation of a Constant-Time Dynamic Storage Allocator](https://www.cs.york.ac.uk/rts/publications/Masmano2008.html), Masmano et al., 2008 | TLSF: constant-time allocation, a fit for GPU sub-allocation and streaming pools | 002 |
| B | [Tree Borrows](https://iris-project.org/pdfs/2025-pldi-treeborrows.pdf), Villani et al., PLDI 2025 | Aliasing model for `unsafe` storage code. Rejects fewer valid programs than Stacked Borrows | 009 |

## Renderer structure and geometry
| P | Work | Use here | Spec |
|---|---|---|---|
| A | [FrameGraph: Extensible Rendering Architecture in Frostbite](https://gdcvault.com/play/1024612/FrameGraph-Extensible-Rendering-Architecture-in), O'Donnell, GDC 2017 | Setup, compile and execute phases, transient memory, decoupled features | 003 |
| A | [Slang: Language Mechanisms for Extensible Real-Time Shading Systems](https://research.nvidia.com/publication/2018-08_slang-language-mechanisms-extensible-real-time-shading-systems), He et al., SIGGRAPH 2018 | Generics and interfaces in place of preprocessor variants, the way materials are extended | 002 |
| A | [GPU-Driven Rendering Pipelines](https://advances.realtimerendering.com/s2015/aaltonenhaar_siggraph2015_combined_final_footer_220dpi.pdf), Haar and Aaltonen, SIGGRAPH 2015 | Cluster culling, two-phase occlusion, indirect draws | 004 |
| B | [The Visibility Buffer](https://jcgt.org/published/0002/02/04/paper.pdf), Burns and Hunt, JCGT 2013 | Store triangle and instance ids, shade later | 004 |
| B | [A Deep Dive into Nanite](https://advances.realtimerendering.com/s2021/Karis_Nanite_SIGGRAPH_Advances_2021_final.pdf), Karis et al., SIGGRAPH 2021 | Cluster hierarchy, streaming, software raster for small triangles | 004, 008 |
| C | [Towards Practical Meshlet Compression](https://arxiv.org/abs/2404.06359), Kuth et al., VMV 2024 | About 5.9 bits per triangle for topology, decoded in the mesh shader | 008 |
| C | [CuRast](https://arxiv.org/abs/2604.21749), 2026 preprint | Compute rasterization of very dense scenes. CUDA, so only ideas transfer | 004 |

## Ray tracing and global illumination
| P | Work | Use here | Spec |
|---|---|---|---|
| A | [Generalized Resampled Importance Sampling](https://research.nvidia.com/labs/rtr/publication/lin2022generalized), Lin et al., SIGGRAPH 2022 | Theory behind all ReSTIR variants. Read first | 004 |
| A | [ReSTIR PT Enhanced](https://research.nvidia.com/labs/rtr/publication/lin2026restirptenhanced/), Lin et al., 2026 | Reported 2 to 3 times faster than earlier ReSTIR PT, with less error. Starting point for M6 | 004 |
| B | [Compatibility-Guided Neighbor Selection for ReSTIR](https://research.nvidia.com/labs/rtr/publication/junkins2026compatibility/junkins2026compatibility.pdf), Junkins et al., 2026 | Better spatial reuse for direct light, GI and path tracing | 004 |
| B | [GI-1.0](https://arxiv.org/abs/2310.19855), AMD, 2022 | Screen and world radiance caches. A cheaper GI tier for weaker GPUs | 004 |
| B | [Screen Space Indirect Lighting with Visibility Bitmask](https://arxiv.org/abs/2301.11376), Therrien et al., 2023 | Sectors instead of two horizons, so thin things let light pass. Bounced light without rays | 033 |
| C | Dynamic Diffuse Global Illumination with Ray-Traced Irradiance Fields, JCGT 8(2), 2019 | Probe-based GI, simple fallback tier | 004 |
| C | [H-PLOC](https://gpuopen.com/download/publications/HPLOC.pdf), Benthin et al., 2024 | Fast GPU BVH builds. The Vulkan driver builds ours, so this matters only for a software path | 004 |

## Reconstruction
| P | Work | Use here | Spec |
|---|---|---|---|
| A | [A Survey of Temporal Antialiasing Techniques](https://research.nvidia.com/labs/rtr/publication/yang2020survey), Yang et al., 2020 | Accumulation, history validation and upsampling for the native upscaler | 004 |
| B | [Spatiotemporal Variance-Guided Filtering](https://cg.ivd.kit.edu/publications/2017/svgf/svgf_preprint.pdf), Schied et al., HPG 2017 | Base of the built-in denoiser | 004 |

## Determinism and portability
| P | Work | Use here | Spec |
|---|---|---|---|
| A | [Determinism in Box2D](https://box2d.org/posts/2024/08/determinism/), 2024 | Reports cross-platform determinism on x64 and ARM without fast-math or fused multiply-add, and with its own `atan2f` | 005 |
| C | [P3375 Reproducible floating-point results](https://open-std.org/JTC1/SC22/WG21/docs/papers/2025/p3375r3.html), WG21 | Which operations are reproducible | 005 |

## Agents
| P | Work | Use here | Spec |
|---|---|---|---|
| A | [SWE-agent: Agent-Computer Interfaces](https://arxiv.org/abs/2405.15793), Yang et al., NeurIPS 2024 | Evidence that an interface designed for agents improves results. Supports `tools/` and the protocol | 006 |
| A | [GBQA](https://arxiv.org/abs/2604.02648), 2026 | 30 games with 124 verified bugs. A model for the M5 exit test | 006 |
| B | [Leveraging LLM Agents for Automated Video Game Testing](https://arxiv.org/abs/2509.22170), 2025 | Agent framework for game testing, used in real QA pipelines | 006 |

## Consequences for the design
1. M2 uses the deterministic subset of ECS concurrency as its definition of a valid schedule.
2. The work-stealing deque is a dependency, not our code.
3. Cross-platform determinism looks reachable for simulation code. Decision D17 adopts it as an option.
4. M6 starts from ReSTIR PT Enhanced, with a radiance-cache tier for weaker GPUs.
5. The M5 exit test uses several planted bugs at graded difficulty, following GBQA.
