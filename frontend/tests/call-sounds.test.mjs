import assert from 'node:assert/strict';
import { test } from 'node:test';
import {
  CallSounds,
  JOIN_NOTES,
  LEAVE_NOTES,
  RING_NOTES,
  RING_PERIOD_MS,
  RING_SECONDS,
  RING_VOLUME,
  TONE_GAP_MS,
  TONE_VOLUME,
  partyChange,
  ringWanted
} from '../src/callSounds.ts';

const party = (userId, deviceId) => ({
  userId,
  deviceId,
  speaking: false,
  reachable: true,
  keyed: true,
  sharing: false,
  muted: false,
  deafened: false
});
const status = (phase, participants, roomId = '!call:example.invalid') => ({
  phase,
  roomId,
  muted: false,
  deafened: false,
  volume: 100,
  participants,
  ended: null,
  joinError: null,
  camera: 'off',
  screen: 'off',
  video: [],
  ringDeclined: false,
  deviceChange: null,
  effectRefused: false,
  mirror: true,
  autoLevel: true,
  micGain: 100
});

// A stand-in for Web Audio that records what each note does.
const fakeAudio = (state = 'running') => {
  const notes = [];
  const context = {
    currentTime: 10,
    state,
    destination: { name: 'out' },
    resumed: 0,
    createOscillator() {
      const note = { type: '', hz: null, start: null, stop: null, connected: null };
      notes.push(note);
      return {
        set type(value) {
          note.type = value;
        },
        frequency: {
          setValueAtTime(value) {
            note.hz = value;
          }
        },
        connect(target) {
          note.connected = target;
        },
        start(time) {
          note.start = time;
        },
        stop(time) {
          note.stop = time;
        }
      };
    },
    createGain() {
      const ramps = [];
      const gain = {
        ramps,
        gain: {
          setValueAtTime: (value, time) => ramps.push(['set', value, time]),
          linearRampToValueAtTime: (value, time) => ramps.push(['linear', value, time]),
          exponentialRampToValueAtTime: (value, time) => ramps.push(['exp', value, time])
        },
        connect(target) {
          gain.connected = target;
        }
      };
      notes.gains = [...(notes.gains ?? []), gain];
      return gain;
    },
    resume() {
      context.resumed += 1;
      return Promise.resolve();
    }
  };
  return { context, notes };
};

// Timers that run only when the test says so.
const fakeTimers = () => {
  const timers = new Map();
  let next = 1;
  return {
    timers,
    every: (run, period) => {
      const id = next++;
      timers.set(id, { run, period });
      return id;
    },
    cancel: (id) => timers.delete(id)
  };
};

test('GIVEN two statuses of one active call WHEN a device appears or goes THEN it is a join or a leave', () => {
  const before = status('active', [party('@a:x', 'A')]);
  assert.equal(partyChange(before, status('active', [party('@a:x', 'A'), party('@b:x', 'B')])), 'join');
  assert.equal(partyChange(before, status('active', [])), 'leave');
  assert.equal(partyChange(before, status('active', [party('@a:x', 'A')])), null);
  // A second device of the same user is another party.
  assert.equal(partyChange(before, status('active', [party('@a:x', 'A'), party('@a:x', 'A2')])), 'join');
  // One left and another came at once: the join wins.
  assert.equal(partyChange(before, status('active', [party('@b:x', 'B')])), 'join');
});

test('GIVEN IDs that would meet across a separator WHEN compared THEN they stay apart', () => {
  const before = status('active', [party('@a:x', 'B C')]);
  const after = status('active', [party('@a:x B', 'C')]);
  assert.equal(partyChange(before, after), 'join');
});

test('GIVEN a join, an end, a new room or no earlier status WHEN compared THEN no tone plays', () => {
  const members = [party('@a:x', 'A'), party('@b:x', 'B')];
  assert.equal(partyChange(null, status('active', members)), null);
  // The members already in the call when this device joins.
  assert.equal(partyChange(status('joining', []), status('active', members)), null);
  // Everybody is gone when the call ends.
  assert.equal(partyChange(status('active', members), status('ended', [])), null);
  assert.equal(partyChange(status('active', members), status('idle', [], null)), null);
  // A call in another room replaced this one.
  assert.equal(partyChange(status('active', members), status('active', [], '!other:example.invalid')), null);
  assert.equal(partyChange(status('active', [], null), status('active', members, null)), null);
});

test('GIVEN the player WHEN a tone plays THEN each note fades in and out on the default output', () => {
  const { context, notes } = fakeAudio();
  const sounds = new CallSounds(() => context);
  assert.equal(sounds.tone('join', 0), true);
  assert.equal(notes.length, JOIN_NOTES.length);
  JOIN_NOTES.forEach((note, index) => {
    assert.equal(notes[index].type, 'sine');
    assert.equal(notes[index].hz, note.hz);
    assert.equal(notes[index].start, 10 + note.start);
    assert.equal(notes[index].stop, 10 + note.start + note.length);
    const ramps = notes.gains[index].ramps;
    assert.deepEqual(ramps[1], ['linear', TONE_VOLUME, 10 + note.start + 0.01]);
    assert.equal(ramps[2][0], 'exp');
    assert.equal(notes.gains[index].connected, context.destination);
  });
});

test('GIVEN tones close together WHEN played THEN only one plays in each gap', () => {
  const { context, notes } = fakeAudio();
  const sounds = new CallSounds(() => context);
  assert.equal(sounds.tone('join', 1000), true);
  assert.equal(sounds.tone('leave', 1000 + TONE_GAP_MS - 1), false);
  assert.equal(sounds.tone('leave', 1000 + TONE_GAP_MS), true);
  assert.equal(notes.length, JOIN_NOTES.length + LEAVE_NOTES.length);
  assert.equal(notes.at(-1).hz, LEAVE_NOTES.at(-1).hz);
});

test('GIVEN a ring WHEN started twice and stopped THEN one ring repeats until the stop, which cuts the ring that plays', () => {
  const { context, notes } = fakeAudio();
  const timers = fakeTimers();
  const sounds = new CallSounds(() => context, timers.every, timers.cancel);
  sounds.startRing();
  sounds.startRing();
  assert.equal(sounds.ringing, true);
  assert.equal(timers.timers.size, 1);
  assert.equal(notes.length, RING_NOTES.length);
  const [{ run, period }] = timers.timers.values();
  assert.equal(period, RING_PERIOD_MS);
  context.currentTime = 13;
  run();
  assert.equal(notes.length, 2 * RING_NOTES.length);
  assert.equal(notes.gains[0].ramps[1][1], RING_VOLUME);
  // A stop 0.1 seconds into the newest ring stops all its notes then, also
  // those not yet started; the earlier ring keeps its own end.
  context.currentTime = 13.1;
  sounds.stopRing();
  sounds.stopRing();
  assert.equal(sounds.ringing, false);
  assert.equal(timers.timers.size, 0);
  RING_NOTES.forEach((note, index) => {
    assert.equal(notes[index].stop, 10 + note.start + note.length);
    assert.equal(notes[RING_NOTES.length + index].stop, 13.1);
  });
  // A new ring plays fresh notes at once after the stop.
  sounds.startRing();
  assert.equal(notes.length, 3 * RING_NOTES.length);
  assert.equal(notes.at(-1).stop, 13.1 + RING_NOTES.at(-1).start + RING_NOTES.at(-1).length);
});

test('GIVEN a suspended context WHEN the ring repeats and then stops THEN no ring piles up and every scheduled note is stopped', () => {
  const { context, notes } = fakeAudio('suspended');
  const timers = fakeTimers();
  const sounds = new CallSounds(() => context, timers.every, timers.cancel);
  sounds.startRing();
  const [{ run }] = timers.timers.values();
  // The audio clock does not move while suspended: the first ring has not
  // ended, so the repeats schedule nothing over it.
  run();
  run();
  assert.equal(notes.length, RING_NOTES.length);
  sounds.stopRing();
  assert.ok(notes.every((note) => note.stop === 10), 'every scheduled note stops now');
  // A new ring rings at once; its repeat waits until the clock passes the
  // end of that ring.
  sounds.startRing();
  assert.equal(notes.length, 2 * RING_NOTES.length);
  const [{ run: repeat }] = timers.timers.values();
  repeat();
  assert.equal(notes.length, 2 * RING_NOTES.length, 'the new ring has not ended');
  context.currentTime = 10 + RING_SECONDS;
  repeat();
  assert.equal(notes.length, 3 * RING_NOTES.length);
});

test('GIVEN a ring WHEN the settings are not read yet, the ringtone is off or the call is deafened THEN no ringtone plays', () => {
  const direct = { direct: 1, room: 0 };
  assert.equal(ringWanted(direct, true, true, true, false), true);
  // The defaults ring; an account that turned the ringtone off must not
  // hear it while its settings load.
  assert.equal(ringWanted(direct, false, true, true, false), false);
  assert.equal(ringWanted(direct, true, false, true, false), false);
  assert.equal(ringWanted(direct, true, true, true, true), false);
  assert.equal(ringWanted({ direct: 0, room: 0 }, true, true, true, false), false);
});

test('GIVEN a room ring WHEN the settings differ THEN only the room ring switch decides the ringtone', () => {
  const room = { direct: 0, room: 1 };
  // `ringSound` governs rings to this user only.
  assert.equal(ringWanted(room, true, false, true, false), true);
  assert.equal(ringWanted(room, true, true, false, false), false);
  assert.equal(ringWanted(room, false, true, true, false), false);
  assert.equal(ringWanted(room, true, true, true, true), false);
  // A direct ring beside a room ring still follows its own switch.
  assert.equal(ringWanted({ direct: 1, room: 1 }, true, true, false, false), true);
  assert.equal(ringWanted({ direct: 1, room: 1 }, true, false, false, false), false);
});

test('GIVEN an audio clock that moves between reads WHEN the ring repeats before its notes end THEN it keeps them and a stop reaches them', () => {
  const { context, notes } = fakeAudio();
  // Each read of the clock is 0.01 seconds later than the one before.
  let clock = 10;
  Object.defineProperty(context, 'currentTime', {
    get() {
      const now = clock;
      clock += 0.01;
      return now;
    }
  });
  const timers = fakeTimers();
  const sounds = new CallSounds(() => context, timers.every, timers.cancel);
  sounds.startRing();
  assert.equal(notes.length, RING_NOTES.length);
  const lastEnd = notes.at(-1).stop;
  const [{ run }] = timers.timers.values();
  // A repeat after the end that an earlier reading gives, but before the
  // notes' own end, schedules nothing.
  clock = lastEnd - 0.005;
  run();
  assert.equal(notes.length, RING_NOTES.length);
  const stopAt = clock;
  sounds.stopRing();
  assert.ok(notes.every((note) => note.stop === stopAt), 'the stop reaches every note');
});

test('GIVEN no Web Audio WHEN sounds play THEN nothing fails and the context is asked for once', () => {
  let asked = 0;
  const timers = fakeTimers();
  const sounds = new CallSounds(
    () => {
      asked += 1;
      return null;
    },
    timers.every,
    timers.cancel
  );
  assert.equal(sounds.tone('join', 0), true);
  sounds.startRing();
  sounds.stopRing();
  assert.equal(asked, 1);
});

test('GIVEN a suspended context or a context that throws WHEN sounds play THEN it is resumed or skipped', () => {
  const suspended = fakeAudio('suspended');
  new CallSounds(() => suspended.context).tone('join', 0);
  assert.equal(suspended.context.resumed, 1);
  const broken = {
    ...fakeAudio().context,
    createOscillator() {
      throw new Error('closed');
    }
  };
  assert.doesNotThrow(() => new CallSounds(() => broken).tone('leave', 0));
});
