Create a base on a far planet, using advanced technologies.

The game can be started with many parameters (in the GUI), allowing a plethora of scenarios.

Hover over items to see their tooltips.

Windows executable and Linux binary can be found here: https://g1zmo.itch.io/asciibase

Have fun!

![In-game view](asciiBase.png)
![a tough scenario](a_tough_scenario.png)

Build Instructions (in Linux, using RustUp/Cargo-1.87):
- type "cargo fast" for a quick linux build (for testing,etc.)
- type "cargo linux-max" for the maximum optimized Linux build (including architecture optimizations)
- type "cargo win-release" for the fully optimized Windows build (a compatible 64bit-build, without architecture-optimizations)

Update R5 (v0.4):
- sounds now have low-latency both in Linux and Windows
- text boxes now clip text correctly
- broken/unpowered airlocks now block movement
- added a Field Manual ([F1]-hotkey or `?`-button)
- added Settings (`Set`-button)
- expanded Statistics (`Stat`-button)
- added Manufacture Limits to Policies (`Pol`-button)
- added a new game mode (which is a sub-mode of the existing Strict-PB1-mode); in this mode, more colony-finetuning is possible for the player
 \_ added Custom Priorities for the 3rd game-mode (`Prio`-button)
- added Guard Bots (with integrated guns)
- added Field Emergency Aid & 2-Carrier Stretcher Rescues
- added Follow/Focus camera
- Visitors now can be picky (need more than the basic infra [which was: powered/functional {landing pad, airlock, O2-generator and H2O-extractor}]), they also might require (powered/pressurized) canteens with water fountains, dining tables and (powered/pressurized) dormitories with enough bunks and just 1 exit (for better sleep)
 \_ Traders are much less picky: they only need a powered/functional landing pad
- 2-carrier stretchers can be created in a lab

Update R6:
- many issues fixed, including AI and airlock-bugs
- implemented some improvements
- added more options

