--!nonstrict
-- %NAME%: a car made in Real, ready to drive.
-- 1. In Studio: Home > Import 3D, and pick the GLB file of this car.
-- 2. Put this in a Script (not a LocalScript) inside the car's model in Workspace.
-- 3. Press Play and sit in the driver's seat. W and S drive, A and D steer, let go to roll.
-- Every number below can be changed.

local Settings = {
	Speed = %SPEED%, -- top speed, in Real's units a second
	Power = %POWER%, -- how hard it pulls, against gravity
	Springs = %SPRINGS%, -- bounces a second: 1 is soft, 3 is a race car
	Shocks = %SHOCKS%, -- 0 keeps bouncing, 1 stops at once
	Travel = %TRAVEL%, -- how far a wheel moves, against its radius
	Steer = %STEER%, -- degrees
	Grip = %GRIP%,
	WheelRadius = 1.4, -- resizes the car to this, in studs, so a player fits. 0 keeps the size
	TestTrack = true, -- bumps in front of the car, to try the suspension
}

-- Which parts belong to what. Anything that isn't here is body. Right, up and back from the middle of the wheels.
local Wheels = {
%WHEELS%}
local Opens = {
%OPENS%}
local SIZE = %SIZE%

local RunService = game:GetService("RunService")
local TweenService = game:GetService("TweenService")
local model = script.Parent
assert(model and model:IsA("Model"), "Put this script inside the car's model")

local function plain(s: string): string
	local t = string.gsub(string.lower(s), "[^%w]", "")
	return (string.gsub(t, "piece%d+$", "")) -- big parts come in pieces
end
local owner = {}
for i, w in Wheels do
	for _, n in w.spin do owner[plain(n)] = { "spin", i } end
	for _, n in w.hub do owner[plain(n)] = { "hub", i } end
end
for i, o in Opens do
	for _, n in o.parts do owner[plain(n)] = { "open", i } end
end
-- The importer may put a part in a model of its own, so its parents count too.
local function role(p)
	local at = p
	while at and at ~= model do
		local r = owner[plain(at.Name)]
		if r then return r end
		at = at.Parent
	end
	return nil
end

local parts, main = {}, {}
for _, p in model:GetDescendants() do
	if p:IsA("BasePart") and string.sub(plain(p.Name), 1, 9) == "testtrack" then
		p:Destroy() -- the track the car was filmed on in Real
	elseif p:IsA("BasePart") then
		table.insert(parts, p)
		p.Anchored = true
		for i, w in Wheels do
			if plain(p.Name) == plain(w.name) or (p.Parent ~= model and plain(p.Parent.Name) == plain(w.name)) then main[i] = main[i] or p end
		end
	end
end
for i, w in Wheels do assert(main[i], "The wheel \"" .. w.name .. "\" isn't in the model. Its name has to stay as it was in Real") end

local function radius(p): number
	local s = { p.Size.X, p.Size.Y, p.Size.Z }
	table.sort(s)
	return s[3] / 2
end
if Settings.WheelRadius > 0 then
	model:ScaleTo(model:GetScale() * Settings.WheelRadius / radius(main[1]))
end
local R = radius(main[1])

-- Which way the car faces, from where its wheels are.
local front, rear, middle = Vector3.zero, Vector3.zero, Vector3.zero
local nf, nr = 0, 0
for i, w in Wheels do
	local at = main[i].Position
	middle += at / #Wheels
	if w.front then front += at; nf += 1 else rear += at; nr += 1 end
end
front /= math.max(nf, 1)
rear /= math.max(nr, 1)
local ahead = front - rear
local base = CFrame.lookAt(middle, middle + Vector3.new(ahead.X, 0, ahead.Z))
local unit = ahead.Magnitude / %BASE% -- studs in one unit of Real
local size = SIZE * unit

local function part(name: string, s: Vector3, at: CFrame): Part
	local p = Instance.new("Part")
	p.Name = name
	p.Size = s
	p.CFrame = at
	p.Transparency = 1
	p.Anchored = true
	p.CanCollide = false
	p.CanQuery = false
	p.Massless = true
	p.Parent = model
	return p
end
local function weld(a, b)
	local w = Instance.new("WeldConstraint")
	w.Part0 = a
	w.Part1 = b
	w.Parent = a
end
-- A joint that can be moved while driving.
local function hinge(a, b)
	local m = Instance.new("Motor6D")
	m.Part0 = a
	m.Part1 = b
	m.C0 = a.CFrame:ToObjectSpace(b.CFrame)
	m.Parent = a
	return m
end

-- The weight: a box low in the car. It also stops the car from going through things.
local core = part("Chassis", Vector3.new(size.X * 0.86, size.Y * 0.5, size.Z * 0.92), base * CFrame.new(0, R * 0.45, 0))
core.CanCollide = true
core.Massless = false
core.CustomPhysicalProperties = PhysicalProperties.new(1, 0.3, 0.1)
local lift = CFrame.new(0, size.Y * 0.36, 0)
core.CFrame *= lift
local drop = lift:Inverse()

for i, w in Wheels do
	w.at = drop * CFrame.new(base:PointToObjectSpace(main[i].Position) - Vector3.new(0, R * 0.45, 0))
	local at = core.CFrame * w.at
	w.spinner = part("Spin " .. i, Vector3.one * 0.2, at)
	w.holder = part("Hub " .. i, Vector3.one * 0.2, at)
	w.spinJoint = hinge(core, w.spinner)
	w.hubJoint = hinge(core, w.holder)
	w.up, w.angle, w.turn = 0, 0, 0
end
for i, o in Opens do
	o.holder = part("Hinge " .. i, Vector3.one * 0.2, base * CFrame.new(o.at * unit))
	o.joint = hinge(core, o.holder)
	o.rest = o.joint.C0
end
for _, p in parts do
	local r = role(p)
	local to = core
	if r then
		if r[1] == "spin" then to = Wheels[r[2]].spinner elseif r[1] == "hub" then to = Wheels[r[2]].holder else to = Opens[r[2]].holder end
	end
	weld(to, p)
	p.Massless = true
	p.CanCollide = false
	p.CanQuery = false
	if r and r[1] == "open" and not Opens[r[2]].prompt then
		local o = Opens[r[2]]
		local q = Instance.new("ProximityPrompt")
		q.ActionText = "Open"
		q.ObjectText = o.name
		q.MaxActivationDistance = math.max(size.X, 10)
		q.RequiresLineOfSight = false
		q.Parent = p
		o.prompt = q
		q.Triggered:Connect(function()
			o.open = not o.open
			q.ActionText = o.open and "Close" or "Open"
			local to = o.open and o.rest * CFrame.fromAxisAngle(o.axis, o.angle) or o.rest
			TweenService:Create(o.joint, TweenInfo.new(0.9, Enum.EasingStyle.Quad, Enum.EasingDirection.InOut), { C0 = to }):Play()
		end)
	end
end

local seat = Instance.new("VehicleSeat")
seat.Name = "Driver"
seat.Size = Vector3.new(2, 0.4, 2)
seat.Transparency = 1
seat.CanCollide = false
seat.Massless = true
seat.HeadsUpDisplay = false
seat.MaxSpeed, seat.Torque, seat.TurnSpeed = 0, 0, 0
seat.CFrame = core.CFrame * CFrame.new(-size.X * 0.2, -size.Y * 0.18, size.Z * 0.02)
seat.Parent = model
weld(core, seat)

if Settings.TestTrack then
	local floor = main[1].Position.Y - R
	local f = Instance.new("Folder")
	f.Name = "Test Track"
	f.Parent = workspace
	local function bump(ahead: number, side: number, wide: number, high: number, i: number)
		-- A cylinder sunk into the floor, so only its top shows.
		local r = R * 2.2
		local b = Instance.new("Part")
		b.Shape = Enum.PartType.Cylinder
		b.Size = Vector3.new(wide, r * 2, r * 2)
		local at = (base * CFrame.new(side, 0, -ahead)).Position
		b.CFrame = CFrame.new(at.X, floor - r + high, at.Z) * base.Rotation
		b.Color = i % 2 == 0 and Color3.fromRGB(242, 168, 20) or Color3.fromRGB(34, 34, 36)
		b.Material = Enum.Material.Asphalt
		b.Anchored = true
		b.Parent = f
	end
	for i = 1, 2 do bump(R * (24 + i * 13), 0, size.X * 1.3, R * 0.3, i) end
	for i = 1, 4 do bump(R * (56 + i * 6), (i % 2 * 2 - 1) * size.X * 0.36, size.X * 0.6, R * 0.38, i) end
	for i = 1, 7 do bump(R * (90 + i * 3), 0, size.X * 1.3, R * 0.14, i) end
end

for _, p in model:GetDescendants() do
	if p:IsA("BasePart") then p.Anchored = false end
end
core:SetNetworkOwner(nil)

local look = RaycastParams.new()
look.FilterType = Enum.RaycastFilterType.Exclude
look.FilterDescendantsInstances = { model }
seat:GetPropertyChangedSignal("Occupant"):Connect(function()
	local who = seat.Occupant
	look.FilterDescendantsInstances = who and { model, who.Parent } or { model }
	-- The server drives, so the springs run in one place.
	task.defer(function() core:SetNetworkOwner(nil) end)
end)

local pulls = 0
for _, w in Wheels do if w.pulls then pulls += 1 end end
local n = #Wheels
local steer = 0
local long = ahead.Magnitude
local TOP = Settings.Speed * unit

RunService.Heartbeat:Connect(function(dt: number)
	dt = math.min(dt, 1 / 30)
	local mass, g = core.AssemblyMass, workspace.Gravity
	local cf = core.CFrame
	local up, forward = cf.UpVector, cf.LookVector
	local go, wheel = seat.ThrottleFloat, seat.SteerFloat
	if not seat.Occupant then go, wheel = 0, 0 end
	local speed = core.AssemblyLinearVelocity:Dot(forward)
	local m = R / 0.37 -- studs in a metre
	local most = math.rad(Settings.Steer) / (1 + (speed / (9 * m)) ^ 2 * 0.55)
	steer += math.clamp(wheel * most - steer, -dt * 2.2, dt * 2.2)
	local om = 2 * math.pi * Settings.Springs
	local stiff, damp = om * om / n, 2 * Settings.Shocks * om / n
	local travel = Settings.Travel * R
	for _, w in Wheels do
		local hub = cf * w.at
		w.turn = 0
		if w.front and math.abs(steer) > 1e-4 then
			-- The inside wheel turns more.
			w.turn = math.atan(long / (long / math.tan(steer) - w.at.Position.X))
		end
		local dir = (cf.Rotation * CFrame.Angles(0, -w.turn, 0)).LookVector
		local flat = Vector3.new(dir.X, 0, dir.Z)
		flat = flat.Magnitude > 1e-3 and flat.Unit or Vector3.zAxis
		-- Feels the ground under the front, the middle and the back of the tire.
		local floor, side = -math.huge, Vector3.yAxis
		for k = -1, 1 do
			local d = k * 0.6 * R
			local from = hub.Position + flat * d + Vector3.new(0, R, 0)
			local hit = workspace:Raycast(from, Vector3.new(0, -(R * 2 + travel + 1), 0), look)
			if hit then
				local y = hit.Position.Y - (R - math.sqrt(R * R - d * d))
				if y > floor then floor, side = y, hit.Normal end
			end
		end
		local x = floor + R - hub.Position.Y
		local was = w.up
		local v = core:GetVelocityAtPosition(hub.Position)
		if x > -travel then
			w.up = math.min(x, travel)
			local load = g / n + stiff * x + damp * math.clamp((w.up - was) / dt, -6 * m, 6 * m)
			if x > travel * 0.8 then load += stiff * 7 * (x - travel * 0.8) end
			load = math.clamp(load, 0, g * 3)
			local across = flat:Cross(Vector3.yAxis)
			local vf, vs = v:Dot(flat), v:Dot(across)
			local push = 0
			if w.pulls and go ~= 0 then
				local top = go > 0 and TOP or TOP * 0.25
				push += go * Settings.Power * g * (go * speed < 0 and 1 or math.max(0, 1 - (speed / top) ^ 2)) / pulls
			end
			local brake = (go * speed < -0.3 * m) and math.abs(go) or 0
			if go == 0 then brake = seat.Occupant and 0.03 or 0.4 end
			push -= math.sign(vf) * math.min(brake * 0.95 * g / n, math.abs(vf) / dt / n)
			local slide = -vs * math.min(14, 0.5 / dt) / n
			local hold = Settings.Grip * load
			local f = Vector2.new(push, slide)
			if f.Magnitude > hold then f = f.Unit * hold end
			local force = up * load + flat * f.X + across * f.Y
			core:ApplyImpulseAtPosition(force * mass * dt, hub.Position + up * (w.up - R * 0.55))
			w.angle += vf / R * dt
		else
			w.up = math.max(was - dt * 4 * m, -travel)
			w.angle += (speed / R + go * 8) * dt
		end
		w.angle %= 2 * math.pi
		local at = w.at * CFrame.new(0, w.up, 0) * CFrame.Angles(0, -w.turn, 0)
		w.hubJoint.C0 = at
		w.spinJoint.C0 = at * CFrame.Angles(-w.angle, 0, 0)
	end
end)
